//! AppKit subset mapped to Win32 (runs on the guest thread).
//!
//! NSWindow → top-level window ("MachdockNSWindow"); plain NSViews are logical
//! containers; controls (NSButton, NSTextField) become child HWNDs of the top-level
//! window positioned from the view hierarchy (Cocoa bottom-left coordinates converted
//! to top-left, scaled by the window DPI). Views that draw themselves (drawRect:) or
//! take mouse events get a "MachdockNSView" child window. The main menu becomes a
//! Win32 menu bar plus accelerator table on every window.
//!
//! Lock discipline: never call Win32 functions that can send messages (and so
//! re-enter the window procedure) or guest code while `rt`/`app` are locked.

use super::foundation::{self, describe, dict_entries, new_notification, nsstr, str_ar};
use super::win::{self, Hwnd, h, wide};
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, MapVirtualKeyW, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub static NSAPP: GuestCell<usize> = GuestCell::new(0);

// ---------------------------------------------------------------- data

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Kind {
    #[default]
    Plain,
    Button,
    TextField,
    PopUp,
    Image,
    Box,
    Segmented,
    Slider,
    Stepper,
    Progress,
    Scroll,
    Clip,
    Scroller,
    Table,
    Header,
    Text,
    /// NSTextView, drawn by the own text system.
    TextView,
    Split,
}

#[path = "appkit2.rs"]
pub mod more;
#[path = "appkit3.rs"]
pub mod extra;
#[path = "autolayout.rs"]
pub mod autolayout;
#[path = "swiftui.rs"]
pub mod swiftui;
#[path = "springs.rs"]
mod springs;
#[path = "nib.rs"]
mod nib;
pub use nib::{parse_nums, set_key};
#[path = "quartz.rs"]
pub mod quartz;
use quartz::with_ctx;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSpec {
    pub size: f64,
    pub bold: bool,
    pub mono: bool,
}

impl Default for FontSpec {
    fn default() -> Self {
        FontSpec { size: 13.0, bold: false, mono: false }
    }
}

pub struct ViewData {
    pub frame: Rect,
    pub superview: Id,
    pub subviews: Vec<Id>,
    pub window: Id,
    pub hidden: bool,
    pub alpha: f64,
    pub autoresize: u64,
    pub autoresizes_subviews: bool,
    pub tag: i64,
    pub kind: Kind,
    pub hwnd: Hwnd,
    pub font: Option<FontSpec>,
    pub enabled: bool,
    pub target: Id,
    pub action: Sel,
    pub text: String,
    pub btn_type: u64,
    pub state: i64,
    pub key_equiv: String,
    pub bezel: u64,
    pub bordered: bool,
    pub editable: bool,
    pub selectable: bool,
    pub bezeled: bool,
    pub draws_bg: bool,
    /// Text field with a clear background colour.
    pub clear_bg: bool,
    pub secure: bool,
    pub text_color: Option<[f64; 4]>,
    pub alignment: u64,
    pub flipped: bool,
    pub delegate: Id,
    pub custom: bool,
    pub placeholder: String,
    /// Top-left of the view inside the window content area (points), set by layout.
    pub abs: (f64, f64),
    /// Image of an image view or button (retained).
    pub image: Id,
    /// Pop-up or context menu (retained).
    pub menu: Id,
    pub selected: i64,
    pub pulls_down: bool,
    pub segments: Vec<Segment>,
    pub box_type: u64,
    pub fill: Option<[f64; 4]>,
    pub cursor: u32,
    pub tip: String,
    pub dimmed: bool,
    pub gap: f64,
    /// Extra room left and right of a label whose Windows text is wider than its frame.
    pub draw_dx: f64,
    /// Upper left corner of the control window inside a view larger than what the window shows.
    pub off: (f64, f64),
    /// Value, minimum, maximum and step of a slider, stepper or progress bar.
    pub num: [f64; 4],
    pub ticks: i64,
    /// Scroll position of a clip view (from the top left).
    pub scroll: (f64, f64),
    /// NSCellImagePosition of a button (5 = image above the title).
    pub img_pos: u64,
    pub table: Option<Box<extra::TableData>>,
    /// Visible part of the control window inside its scroll view (pixels).
    pub region: Option<(i32, i32, i32, i32)>,
    /// Visible part inside a SwiftUI view (from the top left of the superview).
    pub crop: Option<Rect>,
    /// Text field with several lines.
    pub lines: bool,
}

#[derive(Default)]
pub struct Segment {
    pub label: String,
    pub width: f64,
    pub tag: i64,
    pub image: Id,
}

fn new_view_data(kind: Kind, frame: Rect) -> ViewData {
    ViewData {
        frame,
        superview: 0,
        subviews: Vec::new(),
        window: 0,
        hidden: false,
        alpha: 1.0,
        autoresize: 0,
        autoresizes_subviews: true,
        tag: 0,
        kind,
        hwnd: 0,
        font: None,
        enabled: true,
        target: 0,
        action: 0,
        text: String::new(),
        btn_type: 0,
        state: 0,
        key_equiv: String::new(),
        bezel: 1,
        bordered: true,
        editable: kind == Kind::TextField,
        selectable: kind == Kind::TextField,
        bezeled: kind == Kind::TextField,
        draws_bg: kind == Kind::TextField,
        clear_bg: false,
        secure: false,
        text_color: None,
        alignment: 0,
        flipped: false,
        delegate: 0,
        custom: false,
        placeholder: String::new(),
        abs: (0.0, 0.0),
        image: 0,
        menu: 0,
        selected: 0,
        pulls_down: false,
        segments: Vec::new(),
        box_type: 0,
        fill: None,
        cursor: 0,
        tip: String::new(),
        dimmed: false,
        gap: 8.0,
        draw_dx: 0.0,
        off: (0.0, 0.0),
        num: if kind == Kind::Progress { [0.0, 0.0, 100.0, 1.0] } else { [0.0, 0.0, if kind == Kind::Stepper { 59.0 } else { 1.0 }, 1.0] },
        ticks: 0,
        scroll: (0.0, 0.0),
        img_pos: 0,
        table: (kind == Kind::Table).then(|| Box::new(extra::TableData { row_h: 24.0, gap: (3.0, 2.0), ..Default::default() })),
        region: None,
        crop: None,
        lines: false,
    }
}

pub struct WindowData {
    pub hwnd: Hwnd,
    pub title: String,
    pub content: Id,
    pub delegate: Id,
    pub style: u64,
    /// Content rectangle in Cocoa screen coordinates (points, origin bottom-left).
    pub frame: Rect,
    pub visible: bool,
    pub min_size: Size,
    pub bg: Option<[f64; 4]>,
    /// The app wants to see through the window where nothing is drawn.
    pub clear: bool,
    pub controller: Id,
    pub has_menu: bool,
    pub retained_visible: bool,
    /// Strip above the content that shows the toolbar.
    pub toolbar_view: Id,
    pub toolbar_h: f64,
    zorder: Vec<Hwnd>,
}

pub struct MenuData {
    pub title: String,
    pub items: Vec<Id>,
}

pub struct ItemData {
    pub title: String,
    pub action: Sel,
    pub target: Id,
    pub key: String,
    pub mods: u64,
    pub submenu: Id,
    pub separator: bool,
    pub tag: i64,
    pub enabled: bool,
    pub state: i64,
    pub represented: Id,
    pub cmd: u16,
    pub hidden: bool,
}

pub struct AlertData {
    pub message: String,
    pub info: String,
    pub buttons: Vec<String>,
    pub style: u64,
    pub buttons_objs: Vec<Id>,
}

pub struct TimerData {
    pub target: Id,
    pub sel: Sel,
    pub arg: Id,
    pub interval: f64,
    pub repeats: bool,
    /// performSelector:afterDelay: (sends `arg` instead of the timer)
    pub perform: bool,
    pub id: usize,
    pub valid: bool,
    /// Copied block of a block timer.
    pub block: usize,
}

#[derive(Clone, Copy)]
pub enum PathOp {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Rect(Rect),
    Oval(Rect),
    Round(Rect, f64, f64),
    Close,
}

pub struct PathData {
    pub ops: Vec<PathOp>,
    pub width: f64,
}

#[derive(Clone, Copy, Default)]
pub struct EventData {
    pub loc: Point,
    pub kind: u64,
    pub clicks: i64,
    pub mods: u64,
    pub window: Id,
    /// macOS key code and character of a key event.
    pub code: u16,
    pub ch: u32,
    /// Scroll distance (points).
    pub delta: (f64, f64),
}

struct App {
    images: HashMap<String, Id>,
    main_storyboard: Id,
    current_event: Id,
    responder: Id,
    delegate: Id,
    main_menu: Id,
    windows: Vec<Id>,
    launched: bool,
    running: bool,
    stop: bool,
    ctl: HashMap<Hwnd, Id>,
    wins: HashMap<Hwnd, Id>,
    next_ctl: u16,
    next_cmd: u16,
    cmds: HashMap<u16, Id>,
    accel: usize,
    menu_dirty: bool,
    key_window: Id,
    timers: HashMap<usize, Id>,
    script: Vec<String>,
    script_pos: usize,
    script_pause: Option<std::time::Instant>,
    hidden: bool,
    test_mode: bool,
    modal: u32,
    modal_code: i64,
    brushes: HashMap<u32, usize>,
}

static APP: Mutex<Option<App>> = Mutex::new(None);
static SCREEN: AtomicUsize = AtomicUsize::new(0);
static DEFAULTS: AtomicUsize = AtomicUsize::new(0);

#[cfg_attr(debug_assertions, track_caller)]
fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    #[cfg(debug_assertions)]
    let _h = super::held(1);
    let mut g = APP.lock().unwrap_or_else(|e| e.into_inner());
    let a = g.get_or_insert_with(|| {
        let script: Vec<String> = std::env::var("MACHDOCK_GUI_SCRIPT")
            .ok()
            .map(|s| s.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default();
        let test_mode = !script.is_empty();
        App {
            images: HashMap::new(),
            main_storyboard: 0,
            current_event: 0,
            responder: 0,
            delegate: 0,
            main_menu: 0,
            windows: Vec::new(),
            launched: false,
            running: false,
            stop: false,
            ctl: HashMap::new(),
            wins: HashMap::new(),
            next_ctl: 100,
            next_cmd: 1000,
            cmds: HashMap::new(),
            accel: 0,
            menu_dirty: false,
            key_window: 0,
            timers: HashMap::new(),
            script,
            script_pos: 0,
            script_pause: None,
            hidden: match std::env::var("MACHDOCK_GUI_HIDDEN") {
                Ok(v) => v != "0",
                Err(_) => test_mode,
            },
            test_mode,
            modal: 0,
            modal_code: 0,
            brushes: HashMap::new(),
        }
    });
    f(a)
}

/// Forget all AppKit state (new guest run).
pub fn reset() {
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = None;
    NSAPP.set(0);
    SCREEN.store(0, Ordering::SeqCst);
    DEFAULTS.store(0, Ordering::SeqCst);
    more::reset();
}

pub fn test_mode() -> bool {
    app(|a| a.test_mode)
}

/// Write a line to the guest's stdout (keeps ordering with printf output).
fn out_line(s: &str) {
    let line = format!("{s}\n");
    shims::stdio::file_write(shims::STDOUTP.get(), line.as_bytes());
}

fn brush(c: [f64; 4]) -> usize {
    let rgb = win::rgb(c);
    if let Some(b) = app(|a| a.brushes.get(&rgb).copied()) {
        return b;
    }
    // SAFETY: plain GDI object creation.
    let b = unsafe { CreateSolidBrush(rgb) } as usize;
    app(|a| a.brushes.insert(rgb, b));
    b
}

// ---------------------------------------------------------------- payload access

fn kind_for(o: Id) -> Kind {
    if is_kind(o, "NSPopUpButton") {
        Kind::PopUp
    } else if is_kind(o, "NSImageView") {
        Kind::Image
    } else if is_kind(o, "NSBox") {
        Kind::Box
    } else if is_kind(o, "NSSegmentedControl") {
        Kind::Segmented
    } else if is_kind(o, "NSButton") {
        Kind::Button
    } else if is_kind(o, "NSTextField") {
        Kind::TextField
    } else {
        const MORE: [(&str, Kind); 11] = [
            ("NSSlider", Kind::Slider),
            ("NSStepper", Kind::Stepper),
            ("NSProgressIndicator", Kind::Progress),
            ("NSScrollView", Kind::Scroll),
            ("NSClipView", Kind::Clip),
            ("NSScroller", Kind::Scroller),
            ("NSTableView", Kind::Table),
            ("NSTableHeaderView", Kind::Header),
            ("NSTextView", Kind::TextView),
            ("NSText", Kind::Text),
            ("NSSplitView", Kind::Split),
        ];
        MORE.iter().find(|m| is_kind(o, m.0)).map_or(Kind::Plain, |m| m.1)
    }
}

fn ensure_view(o: Id) {
    if o == 0 || rt(|r| matches!(r.payload.get(&o), Some(Payload::View(_)))) {
        return;
    }
    let k = kind_for(o);
    let secure = is_kind(o, "NSSecureTextField");
    let switch = k == Kind::Button && is_kind(o, "NSSwitch");
    rt(|r| {
        let mut d = new_view_data(k, Rect::default());
        d.secure = secure;
        if k == Kind::TextView {
            (d.editable, d.selectable, d.draws_bg) = (true, true, true);
        }
        if switch {
            d.btn_type = 8;
            d.bordered = false;
        }
        r.payload.entry(o).or_insert(Payload::View(Box::new(d)));
    });
}

fn is_view(o: Id) -> bool {
    o != 0 && is_kind(o, "NSView")
}

pub fn vread<R: Default>(o: Id, f: impl FnOnce(&ViewData) -> R) -> R {
    ensure_view(o);
    rt(|r| match r.payload.get(&o) {
        Some(Payload::View(v)) => f(v),
        _ => R::default(),
    })
}

pub fn vwrite<R: Default>(o: Id, f: impl FnOnce(&mut ViewData) -> R) -> R {
    ensure_view(o);
    autolayout::touch();
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::View(v)) => f(v),
        _ => R::default(),
    })
}

pub fn wread<R: Default>(o: Id, f: impl FnOnce(&WindowData) -> R) -> R {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Window(w)) => f(w),
        _ => R::default(),
    })
}

fn wwrite<R: Default>(o: Id, f: impl FnOnce(&mut WindowData) -> R) -> R {
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Window(w)) => f(w),
        _ => R::default(),
    })
}

fn mread<R: Default>(o: Id, f: impl FnOnce(&MenuData) -> R) -> R {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Menu(m)) => f(m),
        _ => R::default(),
    })
}

fn mwrite<R: Default>(o: Id, f: impl FnOnce(&mut MenuData) -> R) -> R {
    ensure_menu(o);
    rt(|r| match r.payload.get_mut(&o) {
        Some(Payload::Menu(m)) => f(m),
        _ => R::default(),
    })
}

fn ensure_menu(o: Id) {
    rt(|r| {
        r.payload.entry(o).or_insert_with(|| Payload::Menu(Box::new(MenuData { title: String::new(), items: Vec::new() })));
    });
}

fn new_item_data() -> ItemData {
    ItemData {
        title: String::new(),
        action: 0,
        target: 0,
        key: String::new(),
        mods: 1 << 20,
        submenu: 0,
        separator: false,
        tag: 0,
        enabled: true,
        state: 0,
        represented: 0,
        cmd: 0,
        hidden: false,
    }
}

fn iread<R: Default>(o: Id, f: impl FnOnce(&ItemData) -> R) -> R {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::MenuItem(i)) => f(i),
        _ => R::default(),
    })
}

fn iwrite<R: Default>(o: Id, f: impl FnOnce(&mut ItemData) -> R) -> R {
    rt(|r| {
        let p = r.payload.entry(o).or_insert_with(|| Payload::MenuItem(Box::new(new_item_data())));
        match p {
            Payload::MenuItem(i) => f(i),
            _ => R::default(),
        }
    })
}

fn menu_changed() {
    app(|a| a.menu_dirty = true);
}

/// Win32 cleanup when a host object is freed (guest thread).
pub fn dispose_payload(o: Id, p: Payload) {
    extra::forget(o);
    kvc::forget(o);
    match p {
        Payload::View(v) => {
            if v.hwnd != 0 {
                app(|a| a.ctl.remove(&v.hwnd));
                // SAFETY: control window owned by this guest thread.
                unsafe { DestroyWindow(h(v.hwnd)) };
            }
        }
        Payload::Window(w) => {
            app(|a| {
                a.wins.remove(&w.hwnd);
                a.windows.retain(|&x| x != o);
                if a.key_window == o {
                    a.key_window = 0;
                }
            });
            if w.hwnd != 0 {
                // SAFETY: top-level window owned by this guest thread.
                unsafe { DestroyWindow(h(w.hwnd)) };
            }
        }
        Payload::Timer(t) => {
            if t.block != 0 {
                shims::darwin::s_block_release(t.block);
            }
            if t.valid && t.id != 0 {
                app(|a| a.timers.remove(&t.id));
                // SAFETY: thread timer created by SetTimer.
                unsafe { KillTimer(std::ptr::null_mut(), t.id) };
            }
        }
        Payload::Any(b) if b.is::<quartz::Mark>() => quartz::disposed(o),
        _ => {}
    }
}

// ---------------------------------------------------------------- GUI setup

fn gui() {
    win::gui_init(Some(wndproc), Some(viewproc));
}

fn app_name() -> String {
    foundation::info_string("CFBundleDisplayName")
        .or_else(|| foundation::info_string("CFBundleName"))
        .unwrap_or_else(foundation::process_name)
}

// ---------------------------------------------------------------- layout

struct Place {
    hwnd: Hwnd,
    rect: (i32, i32, i32, i32),
    show: bool,
    painted: bool,
    view: Id,
    region: Option<(i32, i32, i32, i32)>,
    old_region: Option<(i32, i32, i32, i32)>,
    off: (f64, f64),
    moved: bool,
}

/// Labels painted by Machdock below `v`.
fn label_views(v: Id) -> Vec<Id> {
    let mut out = Vec::new();
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        if v == 0 {
            continue;
        }
        let (label, subs) = vread(v, |d| (d.kind == Kind::TextField && more::is_painted(d), d.subviews.clone()));
        if label {
            out.push(v);
        }
        stack.extend(subs);
    }
    out
}

fn content_size(w: Id) -> (f64, f64) {
    wread(w, |d| (d.frame.w, d.frame.h))
}

/// Recompute and apply positions of all child windows of `w`.
fn relayout(w: Id) {
    let (hwnd, content) = wread(w, |d| (d.hwnd, d.content));
    if hwnd == 0 || content == 0 || extra::held() {
        return;
    }
    extra::tile(content);
    let s = win::scale_of(hwnd);
    let (bar, bar_h) = wread(w, |d| (d.toolbar_view, d.toolbar_h));
    for v in label_views(content).into_iter().chain(label_views(bar)) {
        let Some((text, f, wrap, align, font)) = vread(v, |d| Some((d.text.clone(), d.frame, more::wraps(d), d.alignment, view_font(d)))) else { continue };
        let over = if wrap { 0.0 } else { (win::measure(&text, font.size, font.bold, font.mono).0 + 5.0 - f.w).max(0.0) };
        vwrite(v, |d| d.draw_dx = if align == 2 { (over / 2.0).ceil() } else { over.ceil() });
    }
    let places = rt(|r| {
        let mut abs: Vec<(Id, f64, f64)> = Vec::new();
        let mut places = Vec::new();
        fn walk(r: &Rt, v: Id, ax: f64, ay: f64, vis: bool, s: f64, clip: Option<[f64; 4]>, abs: &mut Vec<(Id, f64, f64)>, out: &mut Vec<Place>, depth: u32) {
            let Some(Payload::View(d)) = r.payload.get(&v) else { return };
            if depth > 200 {
                return;
            }
            let vis = vis && !d.hidden && d.alpha > 0.02;
            abs.push((v, ax, ay));
            if d.hwnd != 0 {
                let (mut x, mut y, mut w, mut hh) = (ax, ay, d.frame.w, d.frame.h);
                if d.kind == Kind::Button && matches!(d.btn_type, 0 | 1 | 2 | 5 | 6 | 7) && d.bezel == 1 && d.bordered && hh >= 28.0 {
                    x += 6.0;
                    w -= 12.0;
                    y += 4.0;
                    hh -= 8.0;
                }
                if d.kind == Kind::TextField && more::is_painted(d) {
                    x -= d.draw_dx;
                    w += 2.0 * d.draw_dx;
                }
                let mut clip = clip;
                let off = match clip {
                    Some(c) if d.kind == Kind::TextView || d.custom && hh * s > 4000.0 => {
                        let (l, t) = (x.max(c[0]), y.max(c[1]));
                        let o = (l - x, t - y);
                        (w, hh) = (((x + w).min(c[2]) - l).max(0.0), ((y + hh).min(c[3]) - t).max(0.0));
                        (x, y) = (l, t);
                        clip = None;
                        o
                    }
                    _ => (0.0, 0.0),
                };
                let rect = ((x * s).round() as i32, (y * s).round() as i32, (w * s).round().max(0.0) as i32, (hh * s).round().max(0.0) as i32);
                let region = clip.and_then(|c| {
                    let p = |v: f64| (v * s).round() as i32;
                    let (l, t) = ((p(c[0]) - rect.0).max(0), (p(c[1]) - rect.1).max(0));
                    let (r, b) = ((p(c[2]) - rect.0).min(rect.2), (p(c[3]) - rect.1).min(rect.3));
                    ((l, t, r, b) != (0, 0, rect.2, rect.3)).then_some((l, t, r.max(l), b.max(t)))
                });
                out.push(Place {
                    view: v,
                    region,
                    old_region: d.region,
                    off,
                    moved: off != d.off,
                    painted: d.custom || more::is_painted(d),
                    hwnd: d.hwnd,
                    rect,
                    show: vis,
                });
            }
            let mut clip = clip;
            if d.kind == Kind::Clip {
                let c = clip.unwrap_or([f64::MIN, f64::MIN, f64::MAX, f64::MAX]);
                clip = Some([c[0].max(ax), c[1].max(ay), c[2].min(ax + d.frame.w), c[3].min(ay + d.frame.h)]);
            }
            for &c in &d.subviews {
                let Some(Payload::View(cd)) = r.payload.get(&c) else { continue };
                let f = cd.frame;
                let (left, top) = match d.kind {
                    Kind::Clip => (-d.scroll.0, -d.scroll.1),
                    _ if d.flipped => (f.x, f.y),
                    _ => (f.x, d.frame.h - f.y - f.h),
                };
                let inner = cd.crop.map_or(clip, |q| {
                    let c = clip.unwrap_or([f64::MIN, f64::MIN, f64::MAX, f64::MAX]);
                    Some([c[0].max(ax + q.x), c[1].max(ay + q.y), c[2].min(ax + q.x + q.w), c[3].min(ay + q.y + q.h)])
                });
                walk(r, c, ax + left, ay + top, vis, s, inner, abs, out, depth + 1);
            }
        }
        walk(r, bar, 0.0, 0.0, true, s, None, &mut abs, &mut places, 0);
        walk(r, content, 0.0, bar_h, true, s, None, &mut abs, &mut places, 0);
        for (v, x, y) in abs {
            if let Some(Payload::View(d)) = r.payload.get_mut(&v) {
                d.abs = (x, y);
            }
        }
        places
    });
    // controls first (tab order), then painted views from front to back
    let mut z: Vec<Hwnd> = places.iter().filter(|p| !p.painted).map(|p| p.hwnd).collect();
    z.extend(places.iter().rev().filter(|p| p.painted).map(|p| p.hwnd));
    if wread(w, |d| d.zorder != z) {
        for &x in &z {
            // SAFETY: own child windows; each goes below the previous one.
            unsafe { SetWindowPos(h(x), HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
        wwrite(w, |d| d.zorder = z);
    }
    for p in places {
        // SAFETY: child windows of `hwnd`, owned by this thread.
        unsafe {
            SetWindowPos(h(p.hwnd), std::ptr::null_mut(), p.rect.0, p.rect.1, p.rect.2, p.rect.3, SWP_NOZORDER | SWP_NOACTIVATE);
            if p.region != p.old_region {
                // the system owns the region from here on
                let rgn = p.region.map_or(std::ptr::null_mut(), |r| CreateRectRgn(r.0, r.1, r.2, r.3));
                SetWindowRgn(h(p.hwnd), rgn, 1);
                vwrite(p.view, |d| d.region = p.region);
            }
            if p.moved {
                vwrite(p.view, |d| d.off = p.off);
                InvalidateRect(h(p.hwnd), std::ptr::null(), 0);
            }
            ShowWindow(h(p.hwnd), if p.show { win::SW_SHOWNA } else { win::SW_HIDE });
        }
    }
}

/// Cocoa autoresizing of `v`'s subviews after its size changed from `old`.
fn resize_subviews(v: Id, old: Size) {
    let (new, subs, auto) = vread(v, |d| (Size { w: d.frame.w, h: d.frame.h }, d.subviews.clone(), d.autoresizes_subviews));
    if vread(v, |d| d.kind == Kind::TextView) {
        extra::textview::resized(v);
    }
    if vread(v, |d| d.kind == Kind::Split) && (new.w != old.w || new.h != old.h) {
        return super::split::layout(v);
    }
    if !auto || (new.w == old.w && new.h == old.h) {
        return;
    }
    let (dw, dh) = (new.w - old.w, new.h - old.h);
    for c in subs {
        let changed = vwrite(c, |d| {
            let m = d.autoresize;
            let before = Size { w: d.frame.w, h: d.frame.h };
            let hx = [(m & 1 != 0), (m & 2 != 0), (m & 4 != 0)];
            let nh = hx.iter().filter(|b| **b).count() as f64;
            if nh > 0.0 {
                let share = dw / nh;
                if hx[0] {
                    d.frame.x += share;
                }
                if hx[1] {
                    d.frame.w = (d.frame.w + share).max(0.0);
                }
            }
            let vy = [(m & 8 != 0), (m & 16 != 0), (m & 32 != 0)];
            let nv = vy.iter().filter(|b| **b).count() as f64;
            if nv > 0.0 {
                let share = dh / nv;
                if vy[0] {
                    d.frame.y += share;
                }
                if vy[1] {
                    d.frame.h = (d.frame.h + share).max(0.0);
                }
            }
            if d.flipped_parent_fix_needed() {
                // nothing: coordinates are relative to the superview's bottom edge
            }
            (before.w != d.frame.w || before.h != d.frame.h).then_some(before)
        });
        if let Some(b) = changed {
            resize_subviews(c, b);
            swiftui::resized(c);
        }
    }
}

impl ViewData {
    fn flipped_parent_fix_needed(&self) -> bool {
        false
    }
}

pub fn set_view_frame(v: Id, f: Rect) {
    let (old, win_, hwnd, custom) = vwrite(v, |d| {
        let old = Size { w: d.frame.w, h: d.frame.h };
        d.frame = f;
        (old, d.window, d.hwnd, d.custom)
    });
    resize_subviews(v, old);
    if win_ != 0 {
        relayout(win_);
    }
    if (custom || vread(v, more::is_painted)) && hwnd != 0 {
        // SAFETY: own child window.
        unsafe { InvalidateRect(h(hwnd), std::ptr::null(), 0) };
    }
    extra::frame_changed(v);
    swiftui::resized(v);
}

// ---------------------------------------------------------------- control windows

fn view_font(d: &ViewData) -> FontSpec {
    d.font.unwrap_or_default()
}

fn is_edit(d: &ViewData) -> bool {
    d.kind == Kind::TextField && (d.editable || d.bezeled || d.draws_bg && d.selectable && d.bordered)
}

fn create_hwnd(v: Id, parent: Hwnd, scale: f64) {
    struct Snap {
        kind: Kind,
        text: String,
        btn_type: u64,
        key: String,
        edit: bool,
        lines: bool,
        editable: bool,
        bezeled: bool,
        alignment: u64,
        enabled: bool,
        font: FontSpec,
        state: i64,
        secure: bool,
        custom: bool,
        placeholder: String,
    }
    let s = vread(v, |d| {
        Some(Snap {
            kind: d.kind,
            text: d.text.clone(),
            btn_type: d.btn_type,
            key: d.key_equiv.clone(),
            edit: is_edit(d),
            lines: d.lines,
            editable: d.editable,
            bezeled: d.bezeled,
            alignment: d.alignment,
            enabled: d.enabled,
            font: view_font(d),
            state: d.state,
            secure: d.secure,
            custom: d.custom,
            placeholder: d.placeholder.clone(),
        })
    });
    let Some(s) = s else { return };
    let (class, mut style, ex) = if s.custom || vread(v, more::is_painted) {
        ("MachdockNSView", 0u32, 0u32)
    } else {
        match s.kind {
            Kind::Button => {
                let st = match s.btn_type {
                    3 => win::BS_AUTOCHECKBOX,
                    4 => win::BS_RADIOBUTTON,
                    1 | 2 | 6 => win::BS_AUTOCHECKBOX | win::BS_PUSHLIKE,
                    _ if s.key == "\r" => win::BS_DEFPUSHBUTTON,
                    _ => 0,
                };
                ("BUTTON", st | win::WS_TABSTOP, 0)
            }
            Kind::TextField if s.edit => {
                let mut st = if s.lines { 0x4 | 0x40 | 0x1000 | win::WS_VSCROLL } else { win::ES_AUTOHSCROLL } | win::WS_TABSTOP;
                if !s.editable {
                    st |= win::ES_READONLY;
                }
                if s.secure {
                    st |= win::ES_PASSWORD;
                }
                st |= match s.alignment {
                    2 => win::ES_CENTER,
                    1 => win::ES_RIGHT,
                    _ => 0,
                };
                ("EDIT", st, 0)
            }
            Kind::TextField => {
                let st = win::SS_NOPREFIX
                    | match s.alignment {
                        2 => win::SS_CENTER,
                        1 => win::SS_RIGHT,
                        _ => win::SS_LEFTNOWORDWRAP,
                    };
                ("STATIC", st, 0)
            }
            // multi-line edit: ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL
            Kind::Text => ("EDIT", 0x4 | 0x40 | 0x1000 | win::WS_VSCROLL | if s.editable { 0 } else { win::ES_READONLY }, 0),
            Kind::PopUp => ("COMBOBOX", win::CBS_DROPDOWNLIST | win::WS_VSCROLL | win::WS_TABSTOP, 0),
            _ => return,
        }
    };
    if !s.enabled {
        style |= win::WS_DISABLED;
    }
    let id = app(|a| {
        a.next_ctl = if a.next_ctl >= 900 { 100 } else { a.next_ctl + 1 };
        a.next_ctl
    });
    let wc = wide(class);
    let text = if matches!(s.kind, Kind::TextField | Kind::Text) { s.text.replace('\n', "\r\n") } else { s.text.replace('&', "&&") };
    let wt = wide(&text);
    // SAFETY: creating a child window of our own top-level window.
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            wc.as_ptr(),
            wt.as_ptr(),
            style | win::WS_CHILD | win::WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            h(parent),
            id as usize as HMENU,
            win::hinstance() as _,
            std::ptr::null(),
        )
    } as usize;
    if hwnd == 0 {
        return;
    }
    let f = win::font(s.font.size, s.font.bold, s.font.mono, scale);
    // SAFETY: messages to our freshly created control.
    unsafe {
        SendMessageW(h(hwnd), win::WM_SETFONT, f, 0);
        if s.kind == Kind::Button && matches!(s.btn_type, 1 | 2 | 3 | 4 | 6) && s.state != 0 {
            SendMessageW(h(hwnd), win::BM_SETCHECK, 1, 0);
        }
        if !s.placeholder.is_empty() {
            let p = wide(&s.placeholder);
            SendMessageW(h(hwnd), win::EM_SETCUEBANNER, 0, p.as_ptr() as isize);
        }
        if s.custom {
            SetWindowPos(h(hwnd), HWND_BOTTOM, 0, 0, 0, 0, win::SWP_NOMOVE | win::SWP_NOSIZE | win::SWP_NOACTIVATE);
        }
    }
    vwrite(v, |d| {
        d.hwnd = hwnd;
        d.region = None;
    });
    if matches!(class, "BUTTON" | "COMBOBOX") {
        extra::dress(hwnd, class == "COMBOBOX");
    }
    if class == "EDIT" && s.kind == Kind::TextField {
        extra::dress_edit(hwnd);
    }
    app(|a| a.ctl.insert(hwnd, v));
    if s.kind == Kind::PopUp {
        more::pop_sync(v);
    }
}

fn destroy_hwnd(v: Id) {
    let hwnd = vwrite(v, |d| {
        let h = d.hwnd;
        if h != 0 && (d.kind == Kind::TextField && is_edit(d) || d.kind == Kind::Text) {
            d.text = win::get_text(h).replace("\r\n", "\n");
        }
        if h != 0 && d.kind == Kind::Button && matches!(d.btn_type, 1 | 2 | 3 | 4 | 6) {
            // SAFETY: query of our own control.
            d.state = (unsafe { SendMessageW(win::h(h), win::BM_GETCHECK, 0, 0) } == 1) as i64;
        }
        d.hwnd = 0;
        h
    });
    if hwnd != 0 {
        app(|a| a.ctl.remove(&hwnd));
        // SAFETY: control owned by this thread.
        unsafe { DestroyWindow(h(hwnd)) };
    }
}

/// Recreate a control after a style change.
fn rebuild_control(v: Id) {
    let (w, hwnd) = vread(v, |d| (d.window, d.hwnd));
    if w == 0 || hwnd == 0 {
        return;
    }
    destroy_hwnd(v);
    let parent = wread(w, |d| d.hwnd);
    create_hwnd(v, parent, win::scale_of(parent));
    relayout(w);
}

fn attach_tree(v: Id, w: Id) {
    let parent = wread(w, |d| d.hwnd);
    let flipped = send_bool0(v, sel!("isFlipped"));
    let custom = guest_implements(v, sel!("drawRect:")) || guest_implements(v, sel!("drawHashMarksAndLabelsInRect:")) || guest_implements(v, sel!("mouseDown:")) || extra::has_gestures(v) || swiftui::is_canvas(v);
    let (kind, subs, hwnd) = vwrite(v, |d| {
        d.window = w;
        d.flipped = flipped;
        d.custom = matches!(d.kind, Kind::Plain | Kind::Scroll | Kind::Clip) && custom;
        (d.kind, d.subviews.clone(), d.hwnd)
    });
    if hwnd == 0 && parent != 0 && (!matches!(kind, Kind::Plain | Kind::Scroll | Kind::Clip) || custom) {
        create_hwnd(v, parent, win::scale_of(parent));
    }
    if guest_implements(v, sel!("resetCursorRects")) {
        send0(v, sel!("resetCursorRects"));
    }
    swiftui::moved(v, true);
    for c in subs {
        attach_tree(c, w);
    }
}

fn detach_tree(v: Id) {
    let subs = vwrite(v, |d| {
        d.window = 0;
        d.subviews.clone()
    });
    swiftui::moved(v, false);
    destroy_hwnd(v);
    for c in subs {
        detach_tree(c);
    }
}

fn add_subview(parent: Id, child: Id) {
    if child == 0 || parent == 0 || child == parent {
        return;
    }
    retain(child);
    remove_from_superview(child);
    vwrite(parent, |d| d.subviews.push(child));
    let w = vwrite(child, |d| {
        d.superview = parent;
        0usize
    });
    let _ = w;
    let pw = vread(parent, |d| d.window);
    if pw != 0 {
        attach_tree(child, pw);
        relayout(pw);
    }
    if guest_implements(child, sel!("viewDidMoveToWindow")) && pw != 0 {
        send0(child, sel!("viewDidMoveToWindow"));
    }
}

fn remove_from_superview(child: Id) {
    let parent = vread(child, |d| d.superview);
    if parent == 0 {
        return;
    }
    let w = vread(child, |d| d.window);
    autolayout::removed(child);
    vwrite(parent, |d| d.subviews.retain(|&x| x != child));
    vwrite(child, |d| d.superview = 0);
    detach_tree(child);
    if w != 0 {
        relayout(w);
    }
    release(child);
}

// ---------------------------------------------------------------- NSResponder / NSView

extern "sysv64" fn noop1(_o: Id, _s: Sel, _a: usize) {}
extern "sysv64" fn noop0(_o: Id, _s: Sel) {}
extern "sysv64" fn ret_self1(o: Id, _s: Sel, _a: usize) -> Id {
    o
}
extern "sysv64" fn ret_nil(_o: Id, _s: Sel) -> Id {
    0
}
extern "sysv64" fn ret_yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn ret_no(_o: Id, _s: Sel) -> i8 {
    0
}

extern "sysv64" fn v_init_with_frame(o: Id, _s: Sel, f: Rect) -> Id {
    let k = kind_for(o);
    let secure = is_kind(o, "NSSecureTextField");
    let switch = k == Kind::Button && is_kind(o, "NSSwitch");
    rt(|r| {
        let mut d = new_view_data(k, f);
        d.secure = secure;
        if k == Kind::TextView {
            (d.editable, d.selectable, d.draws_bg) = (true, true, true);
        }
        if switch {
            d.btn_type = 8;
            d.bordered = false;
        }
        r.payload.insert(o, Payload::View(Box::new(d)));
    });
    o
}
extern "sysv64" fn v_init(o: Id, _s: Sel) -> Id {
    send_id_rect(o, sel!("initWithFrame:"), Rect::default())
}
extern "sysv64" fn v_frame(o: Id, _s: Sel) -> Rect {
    vread(o, |d| d.frame)
}
extern "sysv64" fn v_bounds(o: Id, _s: Sel) -> Rect {
    vread(o, |d| Rect { x: 0.0, y: 0.0, w: d.frame.w, h: d.frame.h })
}
extern "sysv64" fn v_set_frame(o: Id, _s: Sel, f: Rect) {
    set_view_frame(o, f)
}
extern "sysv64" fn v_set_origin(o: Id, _s: Sel, p: Point) {
    let f = vread(o, |d| d.frame);
    set_view_frame(o, Rect { x: p.x, y: p.y, ..f })
}
extern "sysv64" fn v_set_size(o: Id, _s: Sel, sz: Size) {
    let f = vread(o, |d| d.frame);
    set_view_frame(o, Rect { w: sz.w, h: sz.h, ..f })
}
extern "sysv64" fn v_add_subview(o: Id, _s: Sel, c: Id) {
    add_subview(o, c)
}
extern "sysv64" fn v_add_subview_pos(o: Id, _s: Sel, c: Id, _pos: i64, _rel: Id) {
    add_subview(o, c)
}
extern "sysv64" fn v_remove(o: Id, _s: Sel) {
    remove_from_superview(o)
}
extern "sysv64" fn v_subviews(o: Id, _s: Sel) -> Id {
    let s = vread(o, |d| d.subviews.clone());
    ar(foundation::new_array(&s))
}
extern "sysv64" fn v_superview(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.superview)
}
extern "sysv64" fn v_window(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.window)
}
extern "sysv64" fn v_set_hidden(o: Id, _s: Sel, b: u64) {
    let w = vwrite(o, |d| {
        d.hidden = b & 0xFF != 0;
        d.window
    });
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn v_set_alpha(o: Id, _s: Sel, a: f64) {
    let w = vwrite(o, |d| {
        d.alpha = a.clamp(0.0, 1.0);
        d.window
    });
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn v_alpha(o: Id, _s: Sel) -> f64 {
    vread(o, |d| d.alpha)
}
extern "sysv64" fn v_is_hidden(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.hidden) as i8
}
extern "sysv64" fn v_set_autoresizing(o: Id, _s: Sel, m: u64) {
    vwrite(o, |d| d.autoresize = m);
}
extern "sysv64" fn v_autoresizing(o: Id, _s: Sel) -> u64 {
    vread(o, |d| d.autoresize)
}
extern "sysv64" fn v_set_autoresizes(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| d.autoresizes_subviews = b & 0xFF != 0);
}
extern "sysv64" fn v_set_needs_display(o: Id, _s: Sel, _b: u64) {
    invalidate(o)
}
fn invalidate(o: Id) {
    let hwnds: Vec<Hwnd> = vread(o, |d| {
        let mut v = Vec::new();
        if (d.custom || more::is_painted(d)) && d.hwnd != 0 {
            v.push(d.hwnd);
        }
        v
    });
    let mut targets = hwnds;
    if targets.is_empty() {
        // a plain view inside a custom view: repaint the nearest custom ancestor
        let mut p = vread(o, |d| d.superview);
        let mut guard = 0;
        while p != 0 && guard < 100 {
            let (c, hw, sp) = vread(p, |d| (d.custom, d.hwnd, d.superview));
            if c && hw != 0 {
                targets.push(hw);
                break;
            }
            p = sp;
            guard += 1;
        }
    }
    for hw in targets {
        // SAFETY: own child window.
        unsafe { InvalidateRect(h(hw), std::ptr::null(), 0) };
    }
}
extern "sysv64" fn v_display(o: Id, _s: Sel) {
    invalidate(o);
    let hw = vread(o, |d| d.hwnd);
    if hw != 0 {
        // SAFETY: own child window.
        unsafe { UpdateWindow(h(hw)) };
    }
}
extern "sysv64" fn v_tag(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.tag)
}
extern "sysv64" fn v_set_tag(o: Id, _s: Sel, t: i64) {
    vwrite(o, |d| d.tag = t);
}
extern "sysv64" fn v_view_with_tag(o: Id, _s: Sel, t: i64) -> Id {
    fn find(v: Id, t: i64, depth: u32) -> Id {
        if depth > 200 {
            return 0;
        }
        let (tag, subs) = vread(v, |d| (d.tag, d.subviews.clone()));
        if tag == t {
            return v;
        }
        subs.into_iter().map(|c| find(c, t, depth + 1)).find(|&x| x != 0).unwrap_or(0)
    }
    find(o, t, 0)
}
/// Window point (Cocoa, origin bottom-left of the content area) → view coordinates.
fn window_to_view(v: Id, p: Point) -> Point {
    let (abs, f, flipped, w) = vread(v, |d| (d.abs, d.frame, d.flipped, d.window));
    let ch = content_size(w).1 + wread(w, |d| d.toolbar_h);
    let x = p.x - abs.0;
    let top = (ch - p.y) - abs.1;
    Point { x, y: if flipped { top } else { f.h - top } }
}
fn view_to_window(v: Id, p: Point) -> Point {
    let (abs, f, flipped, w) = vread(v, |d| (d.abs, d.frame, d.flipped, d.window));
    let ch = content_size(w).1 + wread(w, |d| d.toolbar_h);
    let top = if flipped { p.y } else { f.h - p.y };
    Point { x: p.x + abs.0, y: ch - (abs.1 + top) }
}
extern "sysv64" fn v_convert_from(o: Id, _s: Sel, p: Point, from: Id) -> Point {
    let wp = if from == 0 { p } else { view_to_window(from, p) };
    window_to_view(o, wp)
}
extern "sysv64" fn v_convert_to(o: Id, _s: Sel, p: Point, to: Id) -> Point {
    let wp = view_to_window(o, p);
    if to == 0 { wp } else { window_to_view(to, wp) }
}

// ---------------------------------------------------------------- NSControl / NSButton / NSTextField

fn control_text(o: Id) -> String {
    let (hwnd, kind, text, edit) = vread(o, |d| (d.hwnd, d.kind, d.text.clone(), is_edit(d)));
    if hwnd != 0 && kind == Kind::TextField && edit {
        let t = win::get_text(hwnd).replace("\r\n", "\n");
        vwrite(o, |d| d.text = t.clone());
        return t;
    }
    text
}
fn set_control_text(o: Id, t: &str) {
    let (hwnd, kind) = vwrite(o, |d| {
        d.text = t.to_string();
        (d.hwnd, d.kind)
    });
    if hwnd != 0 {
        let shown = if kind == Kind::Button { t.replace('&', "&&") } else { t.to_string() };
        win::set_text(hwnd, &shown);
        let (painted, w) = vread(o, |d| (more::is_painted(d), d.window));
        if painted {
            relayout(w);
            more::repaint(o);
        }
    }
    if kind == Kind::Button {
        more::status_changed(o);
    }
}
extern "sysv64" fn c_string_value(o: Id, _s: Sel) -> Id {
    str_ar(&control_text(o))
}
extern "sysv64" fn c_set_string_value(o: Id, _s: Sel, v: Id) {
    set_control_text(o, &nsstr(v))
}
extern "sysv64" fn c_set_object_value(o: Id, _s: Sel, v: Id) {
    set_control_text(o, &if v == 0 { String::new() } else { describe(v) })
}
extern "sysv64" fn c_int_value(o: Id, _s: Sel) -> i32 {
    let t = control_text(o);
    let n = str_ar(&t);
    send0(n, sel!("intValue")) as i32
}
extern "sysv64" fn c_integer_value(o: Id, _s: Sel) -> i64 {
    let n = str_ar(&control_text(o));
    send_i64_0(n, sel!("integerValue"))
}
extern "sysv64" fn c_double_value(o: Id, _s: Sel) -> f64 {
    let n = str_ar(&control_text(o).replace(',', "."));
    send_f64_0(n, sel!("doubleValue"))
}
extern "sysv64" fn c_float_value(o: Id, s: Sel) -> f32 {
    c_double_value(o, s) as f32
}
extern "sysv64" fn c_set_int_value(o: Id, _s: Sel, v: i32) {
    set_control_text(o, &v.to_string())
}
extern "sysv64" fn c_set_integer_value(o: Id, _s: Sel, v: i64) {
    set_control_text(o, &v.to_string())
}
fn fmt_double(v: f64) -> String {
    if v.is_finite() && v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        s.to_string()
    }
}
extern "sysv64" fn c_set_double_value(o: Id, _s: Sel, v: f64) {
    set_control_text(o, &fmt_double(v))
}
extern "sysv64" fn c_set_float_value(o: Id, s: Sel, v: f32) {
    c_set_double_value(o, s, v as f64)
}
extern "sysv64" fn c_is_enabled(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.enabled) as i8
}
extern "sysv64" fn c_set_enabled(o: Id, _s: Sel, b: u64) {
    let e = b & 0xFF != 0;
    let hwnd = vwrite(o, |d| {
        d.enabled = e;
        d.hwnd
    });
    if hwnd != 0 {
        // SAFETY: own control.
        unsafe { EnableWindow(h(hwnd), e as i32) };
    }
}
extern "sysv64" fn c_font(o: Id, _s: Sel) -> Id {
    let f = vread(o, |d| Some(view_font(d))).unwrap_or_default();
    new_font_ar(f)
}
extern "sysv64" fn c_set_font(o: Id, _s: Sel, f: Id) {
    let spec = font_spec(f);
    let (hwnd, w) = vwrite(o, |d| {
        d.font = Some(spec);
        (d.hwnd, d.window)
    });
    if hwnd != 0 {
        let s = win::scale_of(hwnd);
        // SAFETY: own control.
        unsafe { SendMessageW(h(hwnd), win::WM_SETFONT, win::font(spec.size, spec.bold, spec.mono, s), 1) };
        if w != 0 {
            relayout(w);
        }
    }
}
extern "sysv64" fn c_alignment(o: Id, _s: Sel) -> u64 {
    vread(o, |d| d.alignment)
}
extern "sysv64" fn c_set_alignment(o: Id, _s: Sel, a: u64) {
    vwrite(o, |d| d.alignment = a);
    rebuild_control(o);
}
extern "sysv64" fn c_target(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.target)
}
extern "sysv64" fn c_set_target(o: Id, _s: Sel, t: Id) {
    vwrite(o, |d| d.target = t);
}
extern "sysv64" fn c_action(o: Id, _s: Sel) -> Sel {
    vread(o, |d| d.action)
}
extern "sysv64" fn c_set_action(o: Id, _s: Sel, a: Sel) {
    vwrite(o, |d| d.action = a);
}
extern "sysv64" fn c_size_to_fit(o: Id, _s: Sel) {
    let (kind, text, font, btn_type, f) = vread(o, |d| Some((d.kind, d.text.clone(), view_font(d), d.btn_type, d.frame))).unwrap_or((
        Kind::Plain,
        String::new(),
        FontSpec::default(),
        0,
        Rect::default(),
    ));
    let (tw, th) = win::measure(&text, font.size, font.bold, font.mono);
    let (w, hh) = match kind {
        Kind::Button if matches!(btn_type, 3 | 4) => (tw + 24.0, th.max(18.0)),
        Kind::Button if btn_type == 8 => (38.0, 22.0),
        Kind::Button => ((tw + 32.0).max(64.0), 32.0),
        Kind::TextField => (tw + 6.0, (th + 2.0).max(16.0)),
        Kind::Image => {
            let z = more::image_size(vread(o, |d| d.image));
            (z.w, z.h)
        }
        Kind::PopUp => (more::pop_width(o), 26.0),
        Kind::Segmented => (more::segments_width(o), 24.0),
        _ => (f.w, f.h),
    };
    set_view_frame(o, Rect { w, h: hh, ..f });
}
extern "sysv64" fn c_perform_click(o: Id, _s: Sel, _sender: Id) {
    click_control(o, true);
}
extern "sysv64" fn c_send_action(o: Id, _s: Sel, a: Sel, t: Id) -> i8 {
    send_action(a, t, o) as i8
}

/// Button press / text field Enter: update state, send the action.
fn click_control(o: Id, toggle: bool) {
    let (kind, btn_type, target, action, hwnd, sup) = vread(o, |d| (d.kind, d.btn_type, d.target, d.action, d.hwnd, d.superview));
    if kind == Kind::Button && matches!(btn_type, 1 | 2 | 3 | 6 | 8) {
        let state = if hwnd != 0 && btn_type != 8 {
            // SAFETY: own control.
            let cur = unsafe { SendMessageW(h(hwnd), win::BM_GETCHECK, 0, 0) } == 1;
            let now = if toggle { !cur } else { cur };
            if toggle {
                unsafe { SendMessageW(h(hwnd), win::BM_SETCHECK, now as usize, 0) };
            }
            now as i64
        } else {
            1 - vread(o, |d| d.state).clamp(0, 1)
        };
        vwrite(o, |d| d.state = state);
        if btn_type == 8 {
            more::repaint(o);
        }
    }
    if kind == Kind::Button && btn_type == 4 {
        // radio group: siblings with the same action
        let sibs = vread(sup, |d| d.subviews.clone());
        for s in sibs {
            let (k, t, a, hw) = vread(s, |d| (d.kind, d.btn_type, d.action, d.hwnd));
            if k == Kind::Button && t == 4 && a == action {
                let on = s == o;
                vwrite(s, |d| d.state = on as i64);
                if hw != 0 {
                    // SAFETY: own control.
                    unsafe { SendMessageW(h(hw), win::BM_SETCHECK, on as usize, 0) };
                }
            }
        }
    }
    kvc::control_changed(o);
    if action != 0 {
        send_action(action, target, o);
    }
}

extern "sysv64" fn b_cls_with_title(cls: usize, _s: Sel, title: Id, target: Id, action: Sel) -> Id {
    let o = send_id_rect(send0(cls, sel!("alloc")), sel!("initWithFrame:"), Rect::default());
    let text = nsstr(title);
    vwrite(o, |d| {
        d.text = text;
        d.target = target;
        d.action = action;
    });
    c_size_to_fit(o, 0);
    ar(o)
}
fn new_toggle(cls: usize, title: Id, target: Id, action: Sel, ty: u64) -> Id {
    let o = send_id_rect(send0(cls, sel!("alloc")), sel!("initWithFrame:"), Rect::default());
    let text = nsstr(title);
    vwrite(o, |d| {
        d.text = text;
        d.target = target;
        d.action = action;
        d.btn_type = ty;
    });
    c_size_to_fit(o, 0);
    ar(o)
}
extern "sysv64" fn b_cls_checkbox(cls: usize, _s: Sel, title: Id, target: Id, action: Sel) -> Id {
    new_toggle(cls, title, target, action, 3)
}
extern "sysv64" fn b_cls_radio(cls: usize, _s: Sel, title: Id, target: Id, action: Sel) -> Id {
    new_toggle(cls, title, target, action, 4)
}
extern "sysv64" fn b_set_button_type(o: Id, _s: Sel, t: u64) {
    vwrite(o, |d| d.btn_type = t);
    rebuild_control(o);
}
extern "sysv64" fn b_set_bezel(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| d.bezel = b);
    let w = vread(o, |d| d.window);
    if w != 0 {
        relayout(w);
    }
}
extern "sysv64" fn b_bezel(o: Id, _s: Sel) -> u64 {
    vread(o, |d| d.bezel)
}
extern "sysv64" fn b_set_bordered(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| d.bordered = b & 0xFF != 0);
    rebuild_control(o);
}
extern "sysv64" fn b_state(o: Id, _s: Sel) -> i64 {
    let (hwnd, t) = vread(o, |d| (d.hwnd, d.btn_type));
    if hwnd != 0 && matches!(t, 1 | 2 | 3 | 4 | 6) {
        // SAFETY: own control.
        let s = (unsafe { SendMessageW(h(hwnd), win::BM_GETCHECK, 0, 0) } == 1) as i64;
        vwrite(o, |d| d.state = s);
        return s;
    }
    vread(o, |d| d.state)
}
extern "sysv64" fn b_set_state(o: Id, _s: Sel, st: i64) {
    let hwnd = vwrite(o, |d| {
        d.state = st;
        d.hwnd
    });
    if hwnd != 0 {
        // SAFETY: own control.
        unsafe { SendMessageW(h(hwnd), win::BM_SETCHECK, (st != 0) as usize, 0) };
        if vread(o, |d| d.btn_type) == 8 {
            more::repaint(o);
        }
    }
}
extern "sysv64" fn b_key_equiv(o: Id, _s: Sel) -> Id {
    str_ar(&vread(o, |d| d.key_equiv.clone()))
}
extern "sysv64" fn b_set_key_equiv(o: Id, _s: Sel, k: Id) {
    let k = nsstr(k);
    vwrite(o, |d| d.key_equiv = k);
    rebuild_control(o);
}

extern "sysv64" fn t_cls_label(cls: usize, _s: Sel, s: Id) -> Id {
    let o = send_id_rect(send0(cls, sel!("alloc")), sel!("initWithFrame:"), Rect::default());
    let text = nsstr(s);
    vwrite(o, |d| {
        d.text = text;
        d.editable = false;
        d.selectable = false;
        d.bezeled = false;
        d.bordered = false;
        d.draws_bg = false;
    });
    c_size_to_fit(o, 0);
    ar(o)
}
extern "sysv64" fn t_cls_text_field(cls: usize, _s: Sel, s: Id) -> Id {
    let o = send_id_rect(send0(cls, sel!("alloc")), sel!("initWithFrame:"), Rect::default());
    let t = nsstr(s);
    vwrite(o, |d| d.text = t.clone());
    let (tw, _) = win::measure(&t, 13.0, false, false);
    let f = vread(o, |d| d.frame);
    set_view_frame(o, Rect { w: (tw + 10.0).max(96.0), h: 22.0, ..f });
    ar(o)
}
fn tf_flag(o: Id, f: impl FnOnce(&mut ViewData)) {
    let changed = vwrite(o, |d| {
        let before = is_edit(d) as u8 | ((d.editable as u8) << 1) | ((d.bezeled as u8) << 2);
        f(d);
        let after = is_edit(d) as u8 | ((d.editable as u8) << 1) | ((d.bezeled as u8) << 2);
        before != after
    });
    if changed {
        rebuild_control(o);
    }
}
extern "sysv64" fn t_set_editable(o: Id, _s: Sel, b: u64) {
    tf_flag(o, |d| d.editable = b & 0xFF != 0)
}
extern "sysv64" fn t_is_editable(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.editable) as i8
}
extern "sysv64" fn t_set_selectable(o: Id, _s: Sel, b: u64) {
    tf_flag(o, |d| d.selectable = b & 0xFF != 0)
}
extern "sysv64" fn t_set_bezeled(o: Id, _s: Sel, b: u64) {
    tf_flag(o, |d| d.bezeled = b & 0xFF != 0)
}
extern "sysv64" fn t_is_bezeled(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.bezeled) as i8
}
extern "sysv64" fn t_set_bordered(o: Id, _s: Sel, b: u64) {
    tf_flag(o, |d| d.bordered = b & 0xFF != 0)
}
extern "sysv64" fn t_set_draws_bg(o: Id, _s: Sel, b: u64) {
    tf_flag(o, |d| d.draws_bg = b & 0xFF != 0)
}
extern "sysv64" fn t_set_text_color(o: Id, _s: Sel, c: Id) {
    let col = color_of(c);
    let hwnd = vwrite(o, |d| {
        d.text_color = col;
        d.hwnd
    });
    if hwnd != 0 {
        // SAFETY: own control.
        unsafe { InvalidateRect(h(hwnd), std::ptr::null(), 1) };
    }
}
extern "sysv64" fn t_text_color(o: Id, _s: Sel) -> Id {
    let c = vread(o, |d| d.text_color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    new_color_ar(c)
}
extern "sysv64" fn t_set_placeholder(o: Id, _s: Sel, p: Id) {
    let p = nsstr(p);
    vwrite(o, |d| d.placeholder = p);
    rebuild_control(o);
}
extern "sysv64" fn t_placeholder(o: Id, _s: Sel) -> Id {
    str_ar(&vread(o, |d| d.placeholder.clone()))
}
extern "sysv64" fn t_set_delegate(o: Id, _s: Sel, d: Id) {
    vwrite(o, |v| v.delegate = d);
}
extern "sysv64" fn t_delegate(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.delegate)
}

// ---------------------------------------------------------------- NSWindow

const STYLE_TITLED: u64 = 1;
const STYLE_CLOSABLE: u64 = 2;
const STYLE_MINI: u64 = 4;
const STYLE_RESIZABLE: u64 = 8;

fn win_styles(style: u64) -> (u32, u32) {
    let mut ws = win::WS_CLIPCHILDREN;
    if style & STYLE_TITLED != 0 {
        ws |= win::WS_CAPTION | win::WS_SYSMENU;
        if style & STYLE_MINI != 0 {
            ws |= win::WS_MINIMIZEBOX;
        }
        if style & STYLE_RESIZABLE != 0 {
            ws |= win::WS_THICKFRAME | win::WS_MAXIMIZEBOX;
        }
    } else {
        ws |= win::WS_POPUP;
    }
    (ws, win::WS_EX_CONTROLPARENT | win::WS_EX_APPWINDOW)
}

/// Outer window rectangle (pixels) for a Cocoa content rectangle.
fn outer_rect(content: Rect, style: u64, menu: bool, dpi: u32) -> RECT {
    let s = dpi as f64 / 96.0;
    let (_, screen_h, _) = win::screen_rects();
    let top = screen_h - (content.y + content.h);
    let mut rc = RECT {
        left: (content.x * s).round() as i32,
        top: (top * s).round() as i32,
        right: ((content.x + content.w) * s).round() as i32,
        bottom: ((top + content.h) * s).round() as i32,
    };
    let (ws, ex) = win_styles(style);
    // SAFETY: RECT out-parameter.
    unsafe { AdjustWindowRectExForDpi(&mut rc, ws, menu as i32, ex, dpi) };
    rc
}

fn place_window(w: Id) {
    let (hwnd, frame, style, menu) = wread(w, |d| (d.hwnd, d.frame, d.style, d.has_menu));
    if hwnd == 0 {
        return;
    }
    let bar = wread(w, |d| d.toolbar_h);
    let rc = outer_rect(Rect { h: frame.h + bar, ..frame }, style, menu, win::dpi_of(hwnd));
    // SAFETY: own top-level window.
    unsafe {
        SetWindowPos(h(hwnd), std::ptr::null_mut(), rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, win::SWP_NOZORDER | win::SWP_NOACTIVATE)
    };
}

extern "sysv64" fn w_init_content(o: Id, _s: Sel, r: Rect, style: u64, _backing: u64, _defer: u64) -> Id {
    gui();
    let content = send_id_rect(send0(host_class("NSView"), sel!("alloc")), sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: r.w, h: r.h });
    rt(|rr| {
        rr.payload.insert(
            o,
            Payload::Window(Box::new(WindowData {
                hwnd: 0,
                title: String::new(),
                content,
                delegate: 0,
                style,
                frame: r,
                visible: false,
                min_size: Size::default(),
                bg: None,
                clear: false,
                controller: 0,
                has_menu: false,
                retained_visible: false,
                toolbar_view: 0,
                toolbar_h: 0.0,
                zorder: Vec::new(),
            })),
        )
    });
    let (ws, ex) = win_styles(style);
    let rc = outer_rect(r, style, false, win::dpi_of(0));
    let cls = wide("MachdockNSWindow");
    let title = wide("");
    // SAFETY: registered window class; parameters valid.
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            cls.as_ptr(),
            title.as_ptr(),
            ws,
            rc.left,
            rc.top,
            rc.right - rc.left,
            rc.bottom - rc.top,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            win::hinstance() as _,
            std::ptr::null(),
        )
    } as usize;
    if hwnd == 0 {
        fatal("Ein Fenster konnte nicht erstellt werden (CreateWindowEx fehlgeschlagen).");
    }
    wwrite(o, |d| d.hwnd = hwnd);
    app(|a| {
        a.wins.insert(hwnd, o);
        a.windows.push(o);
    });
    // DPI of the target monitor may differ from the system DPI: re-place.
    place_window(o);
    attach_tree(content, o);
    relayout(o);
    o
}
extern "sysv64" fn w_init(o: Id, s: Sel) -> Id {
    w_init_content(o, s, Rect { x: 100.0, y: 100.0, w: 480.0, h: 270.0 }, 15, 2, 0)
}
extern "sysv64" fn w_title(o: Id, _s: Sel) -> Id {
    str_ar(&wread(o, |d| d.title.clone()))
}
extern "sysv64" fn w_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    let hwnd = wwrite(o, |d| {
        d.title = t.clone();
        d.hwnd
    });
    if hwnd != 0 {
        win::set_text(hwnd, &t);
    }
}
extern "sysv64" fn w_content_view(o: Id, _s: Sel) -> Id {
    wread(o, |d| d.content)
}
extern "sysv64" fn w_set_content_view(o: Id, _s: Sel, v: Id) {
    let (old, size) = wread(o, |d| (d.content, (d.frame.w, d.frame.h)));
    if old == v {
        return;
    }
    retain(v);
    if old != 0 {
        detach_tree(old);
        vwrite(old, |d| d.window = 0);
    }
    wwrite(o, |d| d.content = v);
    if v != 0 {
        remove_from_superview(v);
        let before = vwrite(v, |d| {
            let b = Size { w: d.frame.w, h: d.frame.h };
            d.frame = Rect { x: 0.0, y: 0.0, w: size.0, h: size.1 };
            b
        });
        resize_subviews(v, before);
        attach_tree(v, o);
    }
    relayout(o);
    release(old);
}
/// See-through parts get this colour, which Windows then leaves out.
const KEY: [f64; 4] = [237.0 / 255.0, 236.0 / 255.0, 238.0 / 255.0, 1.0];
fn has_material(v: Id) -> bool {
    v != 0 && (is_kind(v, "NSVisualEffectView") || is_kind(v, "NSGlassEffectView") || vread(v, |d| d.subviews.clone()).into_iter().any(has_material))
}
/// Frameless windows with a clear background: rounded panels where they hold a material, else see-through.
fn dress_window(o: Id) {
    let (hwnd, clear, style, content) = wread(o, |d| (d.hwnd, d.clear, d.style, d.content));
    if hwnd == 0 || style & STYLE_TITLED != 0 {
        return;
    }
    let through = clear && !has_material(content);
    if clear {
        wwrite(o, |d| d.bg = through.then_some(KEY));
    }
    let round: u32 = if clear && !through { 2 } else { 1 };
    // SAFETY: own top-level window.
    unsafe {
        let ex = GetWindowLongPtrW(h(hwnd), GWL_EXSTYLE);
        let new = if through { ex | WS_EX_LAYERED as isize } else { ex & !(WS_EX_LAYERED as isize) };
        if new != ex {
            SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, new);
        }
        if through {
            SetLayeredWindowAttributes(h(hwnd), 237 | 236 << 8 | 238 << 16, 255, LWA_COLORKEY);
        }
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h(hwnd), 33, &raw const round as *const _, 4);
        InvalidateRect(h(hwnd), std::ptr::null(), 1);
    }
}
extern "sysv64" fn w_set_style_mask(o: Id, _s: Sel, style: u64) {
    let (hwnd, old) = wwrite(o, |d| {
        let old = d.style;
        d.style = style;
        (d.hwnd, old)
    });
    if hwnd == 0 || win_styles(old) == win_styles(style) {
        return;
    }
    // SAFETY: own top-level window; only the frame bits change.
    unsafe {
        let all = (win::WS_CAPTION | win::WS_SYSMENU | win::WS_MINIMIZEBOX | win::WS_THICKFRAME | win::WS_MAXIMIZEBOX | win::WS_POPUP) as isize;
        let now = GetWindowLongPtrW(h(hwnd), GWL_STYLE);
        SetWindowLongPtrW(h(hwnd), GWL_STYLE, (now & !all) | win_styles(style).0 as isize);
        SetWindowPos(h(hwnd), std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | win::SWP_NOZORDER | win::SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
    place_window(o);
    if wread(o, |d| d.visible) {
        dress_window(o);
    }
}
fn show_window(o: Id, activate: bool) {
    gui();
    dress_window(o);
    let (hwnd, retained) = wwrite(o, |d| {
        d.visible = true;
        let r = d.retained_visible;
        d.retained_visible = true;
        (d.hwnd, r)
    });
    if !retained {
        retain(o);
        more::vc_appear(found2::get(o, "contentVC"), true);
    }
    attach_menu(o);
    more::window_icon(hwnd);
    autolayout::flush_window(o, false);
    if hwnd != 0 && !app(|a| a.hidden) {
        // SAFETY: own top-level window.
        unsafe {
            ShowWindow(h(hwnd), if activate { win::SW_SHOW } else { win::SW_SHOWNA });
            if activate {
                SetForegroundWindow(h(hwnd));
            }
            UpdateWindow(h(hwnd));
        }
    }
    if activate {
        app(|a| a.key_window = o);
    }
}
extern "sysv64" fn w_make_key_front(o: Id, _s: Sel, _sender: Id) {
    show_window(o, true)
}
extern "sysv64" fn w_order_front(o: Id, _s: Sel, _sender: Id) {
    show_window(o, false)
}
extern "sysv64" fn w_order_front_regardless(o: Id, _s: Sel) {
    show_window(o, true)
}
extern "sysv64" fn w_make_key(o: Id, _s: Sel) {
    app(|a| a.key_window = o);
}
fn hide_window(o: Id) {
    let (hwnd, retained) = wwrite(o, |d| {
        d.visible = false;
        let r = d.retained_visible;
        d.retained_visible = false;
        (d.hwnd, r)
    });
    if hwnd != 0 {
        // SAFETY: own top-level window.
        unsafe { ShowWindow(h(hwnd), win::SW_HIDE) };
    }
    app(|a| {
        if a.key_window == o {
            a.key_window = 0;
        }
    });
    if retained {
        more::vc_appear(found2::get(o, "contentVC"), false);
        // balanced with show_window; autorelease so callers up the stack stay safe
        autorelease(o);
    }
}
extern "sysv64" fn w_order_out(o: Id, _s: Sel, _sender: Id) {
    hide_window(o)
}
extern "sysv64" fn w_set_is_visible(o: Id, _s: Sel, b: u64) {
    if b & 0xFF != 0 { show_window(o, false) } else { hide_window(o) }
}
extern "sysv64" fn w_is_visible(o: Id, _s: Sel) -> i8 {
    wread(o, |d| d.visible) as i8
}
extern "sysv64" fn w_is_key(o: Id, _s: Sel) -> i8 {
    (app(|a| a.key_window) == o) as i8
}
extern "sysv64" fn w_center(o: Id, _s: Sel) {
    let (_, _, work) = win::screen_rects();
    wwrite(o, |d| {
        d.frame.x = (work[0] + (work[2] - d.frame.w) / 2.0).round();
        // Cocoa places centred windows slightly above the middle
        d.frame.y = (work[1] + (work[3] - d.frame.h) / 2.0 + (work[3] - d.frame.h) / 6.0).round();
    });
    place_window(o);
}
fn notify(delegate: Id, sel_: Sel, name: &str, object: Id) {
    let n = new_notification(str_ar(name), object, 0);
    if delegate != 0 && responds(delegate, sel_) {
        send1(delegate, sel_, n);
    }
    foundation::post(n);
    release(n);
}
extern "sysv64" fn w_close(o: Id, _s: Sel) {
    let (visible, delegate) = wread(o, |d| (d.visible, d.delegate));
    retain(o);
    notify(delegate, sel!("windowWillClose:"), "NSWindowWillCloseNotification", o);
    if visible || wread(o, |d| d.retained_visible) {
        hide_window(o);
    }
    check_last_window();
    autorelease(o);
}
/// The close button / performClose: path: ask the delegate first.
fn request_close(o: Id) {
    let p = extra::popover_of(o);
    if p != 0 {
        return extra::pop_close(p);
    }
    let delegate = wread(o, |d| d.delegate);
    if delegate != 0 && responds(delegate, sel!("windowShouldClose:")) && !send_bool1(delegate, sel!("windowShouldClose:"), o) {
        return;
    }
    if super::docs::close_window(o) {
        return;
    }
    send0(o, sel!("close"));
}
extern "sysv64" fn w_perform_close(o: Id, _s: Sel, _sender: Id) {
    request_close(o)
}
extern "sysv64" fn w_miniaturize(o: Id, _s: Sel, _sender: Id) {
    let hwnd = wread(o, |d| d.hwnd);
    // SAFETY: own window.
    unsafe { ShowWindow(h(hwnd), win::SW_MINIMIZE) };
}
extern "sysv64" fn w_zoom(o: Id, _s: Sel, _sender: Id) {
    let hwnd = wread(o, |d| d.hwnd);
    // SAFETY: own window.
    unsafe { ShowWindow(h(hwnd), if IsZoomed(h(hwnd)) != 0 { 9 } else { 3 }) };
}
extern "sysv64" fn w_set_delegate(o: Id, _s: Sel, d: Id) {
    let old = wwrite(o, |w| std::mem::replace(&mut w.delegate, d));
    if old != d {
        retain(d);
        release(old);
    }
}
extern "sysv64" fn w_delegate(o: Id, _s: Sel) -> Id {
    wread(o, |d| d.delegate)
}
extern "sysv64" fn w_frame(o: Id, _s: Sel) -> Rect {
    wread(o, |d| {
        let tb = if d.style & STYLE_TITLED != 0 { 28.0 } else { 0.0 };
        Rect { h: d.frame.h + tb, ..d.frame }
    })
}
extern "sysv64" fn w_content_rect(o: Id, _s: Sel) -> Rect {
    wread(o, |d| d.frame)
}
extern "sysv64" fn w_set_frame_display(o: Id, _s: Sel, f: Rect, _display: u64) {
    let tb = wread(o, |d| if d.style & STYLE_TITLED != 0 { 28.0 } else { 0.0 });
    let old = wwrite(o, |d| {
        let old = Size { w: d.frame.w, h: d.frame.h };
        d.frame = Rect { h: (f.h - tb).max(0.0), ..f };
        old
    });
    place_window(o);
    sync_content(o, old);
}
extern "sysv64" fn w_set_frame_display_animate(o: Id, s: Sel, f: Rect, d: u64, _a: u64) {
    w_set_frame_display(o, s, f, d)
}
extern "sysv64" fn w_set_frame_origin(o: Id, _s: Sel, p: Point) {
    wwrite(o, |d| {
        d.frame.x = p.x;
        d.frame.y = p.y;
    });
    place_window(o);
}
extern "sysv64" fn w_set_content_size(o: Id, _s: Sel, sz: Size) {
    let old = wwrite(o, |d| {
        let old = Size { w: d.frame.w, h: d.frame.h };
        // keep the top edge in place (Cocoa keeps the origin = bottom edge; Windows users expect the title bar to stay)
        d.frame.y += d.frame.h - sz.h;
        d.frame.w = sz.w;
        d.frame.h = sz.h;
        old
    });
    place_window(o);
    sync_content(o, old);
}
/// After the content size changed: resize the content view and lay out.
fn sync_content(o: Id, old: Size) {
    let (content, size) = wread(o, |d| (d.content, Size { w: d.frame.w, h: d.frame.h }));
    if content != 0 && (old.w != size.w || old.h != size.h) {
        let before = vwrite(content, |d| {
            let b = Size { w: d.frame.w, h: d.frame.h };
            d.frame.w = size.w;
            d.frame.h = size.h;
            b
        });
        resize_subviews(content, before);
    }
    more::toolbar_layout(o);
    autolayout::flush_window(o, true);
    relayout(o);
}
extern "sysv64" fn w_set_min_size(o: Id, _s: Sel, sz: Size) {
    wwrite(o, |d| d.min_size = sz);
}
extern "sysv64" fn w_style_mask(o: Id, _s: Sel) -> u64 {
    wread(o, |d| d.style)
}
extern "sysv64" fn w_set_bg(o: Id, _s: Sel, c: Id) {
    let col = color_of(c);
    let hwnd = wwrite(o, |d| {
        d.clear = col.is_some_and(|c| c[3] < 0.02);
        d.bg = col.filter(|c| c[3] >= 0.02);
        d.hwnd
    });
    if wread(o, |d| d.visible) {
        dress_window(o);
    }
    // SAFETY: own window.
    unsafe { InvalidateRect(h(hwnd), std::ptr::null(), 1) };
}
extern "sysv64" fn w_make_first_responder(_o: Id, _s: Sel, v: Id) -> i8 {
    let hwnd = if v != 0 && is_view(v) { vread(v, |d| d.hwnd) } else { 0 };
    if hwnd != 0 {
        // SAFETY: own control.
        unsafe { SetFocus(h(hwnd)) };
    }
    app(|a| a.responder = if v != 0 && is_kind(v, "NSWindow") { 0 } else { v });
    1
}
extern "sysv64" fn w_first_responder(o: Id, _s: Sel) -> Id {
    // SAFETY: trivial query.
    let f = unsafe { GetFocus() } as usize;
    app(|a| a.ctl.get(&f).copied()).unwrap_or(o)
}
extern "sysv64" fn w_controller(o: Id, _s: Sel) -> Id {
    wread(o, |d| d.controller)
}
extern "sysv64" fn w_set_controller(o: Id, _s: Sel, c: Id) {
    wwrite(o, |d| d.controller = c);
}
extern "sysv64" fn w_set_autosave(_o: Id, _s: Sel, _n: Id) -> i8 {
    1
}
extern "sysv64" fn w_toggle_full(o: Id, s: Sel, x: Id) {
    w_zoom(o, s, x)
}

// ---------------------------------------------------------------- NSWindowController

extern "sysv64" fn wc_init_window(o: Id, _s: Sel, w: Id) -> Id {
    retain(w);
    rt(|r| r.payload.insert(o, Payload::WinController { window: w }));
    if w != 0 {
        wwrite(w, |d| d.controller = o);
    }
    o
}
fn wc_window_of(o: Id) -> Id {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::WinController { window }) => *window,
        _ => 0,
    })
}
extern "sysv64" fn wc_window(o: Id, _s: Sel) -> Id {
    if wc_window_of(o) == 0 {
        more::wc_load_nib(o);
    }
    wc_window_of(o)
}
extern "sysv64" fn wc_set_window(o: Id, s: Sel, w: Id) {
    let old = wc_window_of(o);
    wc_init_window(o, s, w);
    release(old);
}
extern "sysv64" fn wc_show(o: Id, _s: Sel, _sender: Id) {
    let w = send0(o, sel!("window"));
    send1(w, sel!("makeKeyAndOrderFront:"), o);
}
extern "sysv64" fn wc_close(o: Id, _s: Sel) {
    let w = wc_window_of(o);
    send0(w, sel!("close"));
}

// ---------------------------------------------------------------- NSApplication

fn app_delegate() -> Id {
    app(|a| a.delegate)
}

extern "sysv64" fn a_shared(cls: usize, _s: Sel) -> Id {
    let cur = NSAPP.get();
    if cur != 0 {
        return cur;
    }
    gui();
    let o = create_instance(cls, 0);
    NSAPP.set(o);
    let o2 = send0(o, sel!("init"));
    let o = if o2 != 0 { o2 } else { o };
    NSAPP.set(o);
    o
}
extern "sysv64" fn a_set_delegate(_o: Id, _s: Sel, d: Id) {
    let old = app(|a| std::mem::replace(&mut a.delegate, d));
    if old != d {
        retain(d);
        release(old);
    }
}
extern "sysv64" fn a_delegate(_o: Id, _s: Sel) -> Id {
    app_delegate()
}
extern "sysv64" fn a_set_policy(_o: Id, _s: Sel, _p: i64) -> i8 {
    1
}
extern "sysv64" fn a_policy(_o: Id, _s: Sel) -> i64 {
    0
}
fn finish_launching() {
    if app(|a| std::mem::replace(&mut a.launched, true)) {
        return;
    }
    let me = NSAPP.get();
    let d = app_delegate();
    notify(d, sel!("applicationWillFinishLaunching:"), "NSApplicationWillFinishLaunchingNotification", me);
    notify(d, sel!("applicationDidFinishLaunching:"), "NSApplicationDidFinishLaunchingNotification", me);
    gaps::launch_documents(app_delegate());
    refresh_menus();
    start_script();
}
extern "sysv64" fn a_finish_launching(_o: Id, _s: Sel) {
    finish_launching()
}
extern "sysv64" fn a_run(_o: Id, _s: Sel) {
    gui();
    finish_launching();
    run_loop(None);
}
extern "sysv64" fn a_stop(_o: Id, _s: Sel, _sender: Id) {
    app(|a| {
        if a.modal > 0 {
            a.modal_code = -1000;
        }
        a.stop = true
    });
    // SAFETY: wakes our own message loop.
    unsafe { PostMessageW(std::ptr::null_mut(), 0, 0, 0) };
}
pub fn terminate() -> ! {
    let me = NSAPP.get();
    let d = app_delegate();
    let wins: Vec<Id> = app(|a| a.windows.clone());
    notify(d, sel!("applicationWillTerminate:"), "NSApplicationWillTerminateNotification", me);
    for w in wins {
        let hwnd = wread(w, |x| x.hwnd);
        if hwnd != 0 {
            // SAFETY: own window.
            unsafe { DestroyWindow(h(hwnd)) };
        }
    }
    more::remove_tray();
    shims::misc::s_exit(0)
}
extern "sysv64" fn a_terminate(_o: Id, _s: Sel, _sender: Id) {
    let d = app_delegate();
    if d != 0 && responds(d, sel!("applicationShouldTerminate:")) && send1(d, sel!("applicationShouldTerminate:"), NSAPP.get()) as u64 & 0xFFFF_FFFF == 0 {
        return;
    }
    if !super::docs::review_unsaved() {
        return;
    }
    terminate()
}
extern "sysv64" fn a_set_main_menu(_o: Id, _s: Sel, m: Id) {
    retain(m);
    let old = app(|a| std::mem::replace(&mut a.main_menu, m));
    release(old);
    refresh_menus();
}
extern "sysv64" fn a_main_menu(_o: Id, _s: Sel) -> Id {
    app(|a| a.main_menu)
}
extern "sysv64" fn a_windows(_o: Id, _s: Sel) -> Id {
    let w = app(|a| a.windows.clone());
    ar(foundation::new_array(&w))
}
extern "sysv64" fn a_key_window(_o: Id, _s: Sel) -> Id {
    app(|a| a.key_window)
}
extern "sysv64" fn a_send_action(_o: Id, _s: Sel, a: Sel, t: Id, from: Id) -> i8 {
    send_action(a, t, from) as i8
}
extern "sysv64" fn a_hide(_o: Id, _s: Sel, _x: Id) {
    for w in app(|a| a.windows.clone()) {
        let hwnd = wread(w, |d| d.hwnd);
        // SAFETY: own window.
        unsafe { ShowWindow(h(hwnd), win::SW_MINIMIZE) };
    }
}
extern "sysv64" fn a_about(_o: Id, _s: Sel, _x: Id) {
    let name = app_name();
    let version = foundation::info_string("CFBundleShortVersionString").unwrap_or_default();
    let info = if version.is_empty() { "Läuft mit Machdock unter Windows.".to_string() } else { format!("Version {version}\n\nLäuft mit Machdock unter Windows.") };
    show_alert(&format!("Über {name}"), &name, &info, &[], false);
}
extern "sysv64" fn a_is_running(_o: Id, _s: Sel) -> i8 {
    app(|a| a.running) as i8
}
extern "sysv64" fn a_run_modal(_o: Id, _s: Sel, w: Id) -> i64 {
    show_window(w, true);
    app(|a| {
        a.modal += 1;
        a.modal_code = 0;
    });
    run_loop(Some(w));
    app(|a| {
        a.modal = a.modal.saturating_sub(1);
        a.stop = false;
        a.modal_code
    })
}
extern "sysv64" fn a_stop_modal_code(_o: Id, _s: Sel, code: i64) {
    app(|a| {
        a.modal_code = code;
        a.stop = true
    });
    // SAFETY: wakes our own message loop.
    unsafe { PostMessageW(std::ptr::null_mut(), 0, 0, 0) };
}
extern "sysv64" fn a_stop_modal(o: Id, s: Sel) {
    a_stop_modal_code(o, s, -1000)
}

/// Send an action through the target or the (simplified) responder chain.
pub fn send_action(action: Sel, target: Id, sender: Id) -> bool {
    if target != 0 {
        if responds(target, action) {
            send1(target, action, sender);
            return true;
        }
        return false;
    }
    // Standard editing actions go to the focused edit control.
    let edit_msg = match sel_name(action).as_str() {
        "cut:" => Some(win::WM_CUT),
        "copy:" => Some(win::WM_COPY),
        "paste:" => Some(win::WM_PASTE),
        "delete:" => Some(win::WM_CLEAR),
        "undo:" => Some(win::EM_UNDO),
        "selectAll:" => Some(win::EM_SETSEL),
        _ => None,
    };
    // SAFETY: trivial query.
    let focus = unsafe { GetFocus() } as usize;
    let focus_obj = app(|a| a.ctl.get(&focus).copied()).unwrap_or(0);
    if let Some(m) = edit_msg
        && focus_obj != 0
        && vread(focus_obj, |d| d.kind == Kind::TextField)
    {
        // SAFETY: own edit control.
        unsafe {
            if m == win::EM_SETSEL {
                SendMessageW(h(focus), m, 0, -1);
            } else {
                SendMessageW(h(focus), m, 0, 0);
            }
        }
        return true;
    }
    let key = app(|a| a.key_window);
    let sender_win = if sender != 0 && is_view(sender) { vread(sender, |d| d.window) } else { 0 };
    let first = if focus_obj != 0 { focus_obj } else { app(|a| a.responder) };
    let first = if first != 0 && is_view(first) && vread(first, |d| d.window) == 0 { 0 } else { first };
    let content = |w: Id| if w == 0 { 0 } else { found2::get(w, "contentVC") };
    let from = if sender_win != 0 { sender } else { 0 };
    match chain::target(action, sender, &[first, from, sender_win, key, content(sender_win), content(key), NSAPP.get(), app_delegate(), gaps::document_controller()]) {
        0 => false,
        t => {
            send1(t, action, sender);
            true
        }
    }
}

fn visible_windows() -> usize {
    let ws = app(|a| a.windows.clone());
    ws.into_iter().filter(|&w| wread(w, |d| d.visible)).count()
}

fn check_last_window() {
    if visible_windows() > 0 || !app(|a| a.launched) {
        return;
    }
    let d = app_delegate();
    if d != 0
        && responds(d, sel!("applicationShouldTerminateAfterLastWindowClosed:"))
        && send_bool1(d, sel!("applicationShouldTerminateAfterLastWindowClosed:"), NSAPP.get())
    {
        terminate();
    }
}

fn run_loop(modal: Option<Id>) {
    app(|a| {
        a.running = true;
        a.stop = false;
    });
    win::set_main_thread();
    loop {
        dispatch::drain_main();
        if app(|a| std::mem::replace(&mut a.stop, false)) {
            break;
        }
        if let Some(w) = modal
            && !wread(w, |d| d.visible)
        {
            break;
        }
        if app(|a| std::mem::replace(&mut a.menu_dirty, false)) {
            refresh_menus();
        }
        autolayout::flush();
        // SAFETY: standard message loop on the guest thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if r == 0 || r == -1 {
                break;
            }
            let token = pool_push();
            if !pre_translate(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            pool_pop(token);
        }
    }
    app(|a| a.running = false);
}

/// Accelerators, Enter in text fields, dialog-style keyboard navigation.
fn pre_translate(msg: &MSG) -> bool {
    if matches!(msg.message, 0x020A | 0x020E) && extra::wheel(msg) {
        return true;
    }
    if msg.message == 0x0312 && msg.hwnd.is_null() {
        more::hot_key(msg.wParam as i32);
        return true;
    }
    // SAFETY: Win32 calls with the message we just received.
    unsafe {
        let top = GetAncestor(msg.hwnd, GA_ROOT) as usize;
        let accel = app(|a| a.accel);
        if accel != 0 && top != 0 && TranslateAcceleratorW(h(top), accel as HACCEL, msg) != 0 {
            return true;
        }
        if more::key_message(msg) {
            return true;
        }
        if msg.message == win::WM_KEYDOWN && msg.wParam == win::VK_RETURN {
            let obj = app(|a| a.ctl.get(&(msg.hwnd as usize)).copied()).unwrap_or(0);
            if obj != 0 && vread(obj, |d| d.kind == Kind::TextField && d.action != 0) {
                click_control(obj, false);
                return true;
            }
        }
        let is_ours = app(|a| a.wins.contains_key(&top));
        if is_ours && IsDialogMessageW(h(top), msg) != 0 {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------- window procedures

fn win_of(hwnd: Hwnd) -> Id {
    app(|a| a.wins.get(&hwnd).copied()).unwrap_or(0)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hw = hwnd as usize;
    match msg {
        win::WM_COMMAND => {
            let w = win_of(hw);
            if w != 0 {
                on_command(w, (wp & 0xFFFF) as u16, ((wp >> 16) & 0xFFFF) as u32, lp as usize);
                return 0;
            }
        }
        win::WM_CLOSE => {
            let w = win_of(hw);
            if w != 0 {
                request_close(w);
                return 0;
            }
        }
        win::WM_SIZE => {
            let w = win_of(hw);
            if w != 0 && wp != 1 {
                let s = win::scale_of(hw);
                let (cw, ch) = ((lp & 0xFFFF) as f64 / s, (((lp >> 16) & 0xFFFF) as f64 / s - wread(w, |d| d.toolbar_h)).max(0.0));
                let old = wwrite(w, |d| {
                    let old = Size { w: d.frame.w, h: d.frame.h };
                    d.frame.y += d.frame.h - ch;
                    d.frame.w = cw;
                    d.frame.h = ch;
                    old
                });
                if (old.w - cw).abs() > 0.01 || (old.h - ch).abs() > 0.01 {
                    sync_content(w, old);
                    let d = wread(w, |x| x.delegate);
                    if d != 0 && responds(d, sel!("windowDidResize:")) {
                        notify(d, sel!("windowDidResize:"), "NSWindowDidResizeNotification", w);
                    }
                }
            }
        }
        win::WM_MOVE => {
            let w = win_of(hw);
            if w != 0 {
                let s = win::scale_of(hw);
                let (x, y) = ((lp & 0xFFFF) as i16 as f64 / s, ((lp >> 16) & 0xFFFF) as i16 as f64 / s);
                let (_, screen_h, _) = win::screen_rects();
                wwrite(w, |d| {
                    d.frame.x = x;
                    d.frame.y = screen_h - y - d.frame.h - d.toolbar_h;
                });
            }
        }
        win::WM_ACTIVATE => {
            let w = win_of(hw);
            if w != 0 && (wp & 0xFFFF) != 0 {
                app(|a| a.key_window = w);
            } else if w != 0 {
                extra::deactivated(w);
            }
        }
        win::WM_GETMINMAXINFO => {
            let w = win_of(hw);
            if w != 0 {
                let (min, style) = wread(w, |d| (d.min_size, d.style));
                if min.w > 0.0 || min.h > 0.0 {
                    let rc = outer_rect(Rect { x: 0.0, y: 0.0, w: min.w, h: min.h + wread(w, |d| d.toolbar_h) }, style, wread(w, |d| d.has_menu), win::dpi_of(hw));
                    let mmi = lp as *mut MINMAXINFO;
                    if !mmi.is_null() {
                        (*mmi).ptMinTrackSize = POINT { x: rc.right - rc.left, y: rc.bottom - rc.top };
                    }
                    return 0;
                }
            }
        }
        win::WM_CTLCOLORSTATIC | win::WM_CTLCOLOREDIT => {
            let ctl = app(|a| a.ctl.get(&(lp as usize)).copied()).unwrap_or(0);
            let w = win_of(hw);
            let bg = wread(w, |d| d.bg);
            let hdc = wp as HDC;
            if ctl != 0 {
                let (color, edit) = vread(ctl, |d| (d.text_color, is_edit(d) || d.kind == Kind::Text));
                if let Some(c) = color {
                    SetTextColor(hdc, win::rgb(c));
                }
                if msg == win::WM_CTLCOLORSTATIC && !edit {
                    SetBkMode(hdc, 1);
                    return match more::backdrop(ctl).or(bg) {
                        Some(c) => brush(c) as LRESULT,
                        None => GetSysColorBrush(win::COLOR_BTNFACE) as LRESULT,
                    };
                }
                if edit && let Some(c) = vread(ctl, |d| d.fill) {
                    SetBkColor(hdc, win::rgb(c));
                    return brush(c) as LRESULT;
                }
                if msg == win::WM_CTLCOLORSTATIC && edit {
                    SetBkColor(hdc, GetSysColor(win::COLOR_WINDOW));
                    return GetSysColorBrush(win::COLOR_WINDOW) as LRESULT;
                }
            }
        }
        win::WM_ERASEBKGND => {
            let w = win_of(hw);
            if let Some(c) = wread(w, |d| d.bg) {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                FillRect(wp as HDC, &rc, brush(c) as HBRUSH);
                return 1;
            }
        }
        win::WM_DPICHANGED => {
            let w = win_of(hw);
            let rc = lp as *const RECT;
            if w != 0 && !rc.is_null() {
                let r = *rc;
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, win::SWP_NOZORDER | win::SWP_NOACTIVATE);
                refont(w);
                relayout(w);
                return 0;
            }
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn refont(w: Id) {
    let hwnd = wread(w, |d| d.hwnd);
    let s = win::scale_of(hwnd);
    let ctls: Vec<(Hwnd, Id)> = app(|a| a.ctl.iter().map(|(k, v)| (*k, *v)).collect());
    for (c, v) in ctls {
        let (vw, f) = vread(v, |d| (d.window, Some(view_font(d))));
        if vw == w
            && let Some(f) = f
        {
            // SAFETY: own control.
            unsafe { SendMessageW(h(c), win::WM_SETFONT, win::font(f.size, f.bold, f.mono, s), 1) };
        }
    }
}

fn on_command(w: Id, id: u16, code: u32, ctl_hwnd: Hwnd) {
    if ctl_hwnd == 0 {
        // menu / accelerator
        if let Some(item) = app(|a| a.cmds.get(&id).copied()) {
            perform_item(item);
        }
        return;
    }
    if id == win::IDOK || id == win::IDCANCEL {
        // Enter/Escape via IsDialogMessage: default / cancel button
        // SAFETY: plain query of the focused control.
        let focus = unsafe { GetFocus() } as usize;
        let field = app(|a| a.ctl.get(&focus).copied()).unwrap_or(0);
        if id == win::IDOK && field != 0 && swiftui::field_enter(field) {
            return;
        }
        let want = if id == win::IDOK { "\r" } else { "\u{1b}" };
        if swiftui::key_down(w, field, if id == win::IDOK { 0x0D } else { 0x1B }, 0, false) {
            return;
        }
        let ctls: Vec<Id> = app(|a| a.ctl.values().copied().collect());
        for c in ctls {
            let (vw, k, key, hw) = vread(c, |d| (d.window, d.kind, d.key_equiv.clone(), d.hwnd));
            if vw == w && k == Kind::Button && key == want && hw != 0 {
                click_control(c, false);
                return;
            }
        }
        return;
    }
    let Some(obj) = app(|a| a.ctl.get(&ctl_hwnd).copied()) else { return };
    let kind = vread(obj, |d| d.kind);
    match (kind, code) {
        (Kind::Button, win::BN_CLICKED) => {
            let t = vread(obj, |d| d.btn_type);
            // radio buttons are non-automatic: toggle them ourselves
            click_control(obj, t == 4 && false);
        }
        (Kind::PopUp, win::CBN_SELCHANGE) => {
            // SAFETY: query of our own combo box.
            let i = unsafe { SendMessageW(h(ctl_hwnd), win::CB_GETCURSEL, 0, 0) };
            more::pop_picked(obj, i as i64);
        }
        (Kind::TextField, win::EN_CHANGE) => {
            let t = win::get_text(ctl_hwnd).replace("\r\n", "\n");
            let del = vwrite(obj, |d| {
                d.text = t;
                d.delegate
            });
            if del != 0 && responds(del, sel!("controlTextDidChange:")) {
                notify(del, sel!("controlTextDidChange:"), "NSControlTextDidChangeNotification", obj);
            }
            swiftui::field_changed(obj);
            kvc::control_changed(obj);
        }
        (Kind::TextField, 0x100 | 0x200) => swiftui::field_focus(obj, code == 0x100),
        (Kind::Text, win::EN_CHANGE) => {
            let del = vread(obj, |d| d.delegate);
            notify(del, sel!("textDidChange:"), "NSTextDidChangeNotification", obj);
        }
        _ => {}
    }
}

/// Keys a test script pretends to hold.
static FORCED_MODS: AtomicUsize = AtomicUsize::new(0);
/// NSEventModifierFlags of the keys held down (Ctrl stands for Command).
fn key_mods() -> u64 {
    // SAFETY: trivial key state queries.
    unsafe {
        let mut m = FORCED_MODS.load(Ordering::SeqCst) as u64;
        for (vk, bit) in [(0x10, 17), (0x11, 20), (0x12, 19)] {
            if GetKeyState(vk) < 0 {
                m |= 1 << bit;
            }
        }
        m
    }
}

fn mouse_event(v: Id, kind: u64, lp: LPARAM, clicks: i64) {
    let (hwnd, w, abs, dx) = vread(v, |d| (d.hwnd, d.window, d.abs, if d.kind == Kind::TextField { d.draw_dx } else { 0.0 }));
    let s = win::scale_of(hwnd);
    let off = vread(v, |d| d.off);
    let abs = (abs.0 - dx + off.0, abs.1 + off.1);
    let (x, y) = ((lp & 0xFFFF) as i16 as f64 / s, ((lp >> 16) & 0xFFFF) as i16 as f64 / s);
    let ch = content_size(w).1 + wread(w, |d| d.toolbar_h);
    let loc = Point { x: abs.0 + x, y: ch - (abs.1 + y) };
    let e = retain(more::set_event(EventData { loc, kind, clicks, mods: key_mods(), window: w, ..Default::default() }));
    let sel_ = match kind {
        1 => sel!("mouseDown:"),
        2 => sel!("mouseUp:"),
        6 => sel!("mouseDragged:"),
        3 => sel!("rightMouseDown:"),
        _ => sel!("mouseMoved:"),
    };
    if responds(v, sel_) {
        send1(v, sel_, e);
    }
    release(e);
}

/// Number of clicks in quick succession at about the same place.
fn clicks(hw: Hwnd, lp: LPARAM) -> i64 {
    static LAST: Mutex<Option<(std::time::Instant, Hwnd, i32, i32, i64)>> = Mutex::new(None);
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    // SAFETY: plain query of a system setting.
    let gap = std::time::Duration::from_millis(unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64);
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let n = match *l {
        Some((t, w, a, b, n)) if w == hw && t.elapsed() < gap && (a - x).abs() < 5 && (b - y).abs() < 5 => n + 1,
        _ => 1,
    };
    *l = Some((std::time::Instant::now(), hw, x, y, n));
    n
}

fn ctl_mouse(v: Id, hw: Hwnd, phase: u8, lp: LPARAM) {
    let s = win::scale_of(hw);
    extra::mouse(v, phase, (lp & 0xFFFF) as i16 as f64 / s, ((lp >> 16) & 0xFFFF) as i16 as f64 / s);
}

unsafe extern "system" fn viewproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hw = hwnd as usize;
    let v = app(|a| a.ctl.get(&hw).copied()).unwrap_or(0);
    if v != 0 {
        match msg {
            win::WM_PAINT => {
                paint_view(v, hw);
                return 0;
            }
            win::WM_ERASEBKGND => return 1,
            0x0102 if vread(v, |d| d.kind == Kind::TextView) => {
                // WM_CHAR
                extra::textview::typed(v, wp as u16);
                return 0;
            }
            0x0007 | 0x0008 if vread(v, |d| d.kind == Kind::TextView) => {
                // WM_SETFOCUS, WM_KILLFOCUS
                extra::textview::focus(v, msg == 0x0007);
                return 0;
            }
            0x0087 if vread(v, |d| d.kind == Kind::TextView) => return 0x84, // WM_GETDLGCODE: all keys
            0x0020 if vread(v, |d| d.kind == Kind::TextView) => {
                more::apply_cursor(32513); // IDC_IBEAM
                return 1;
            }
            0x010D if vread(v, |d| d.kind == Kind::TextView) => extra::textview::input_method(v), // WM_IME_STARTCOMPOSITION
            0x0084 if !more::takes_mouse(v) => return -1, // WM_NCHITTEST → HTTRANSPARENT
            0x0020 if vread(v, |d| d.cursor) != 0 => {
                more::apply_cursor(vread(v, |d| d.cursor));
                return 1;
            }
            win::WM_RBUTTONDOWN if swiftui::is_canvas(v) && {
                let s = win::scale_of(hw);
                swiftui::secondary(v, (lp & 0xFFFF) as i16 as f64 / s, ((lp >> 16) & 0xFFFF) as i16 as f64 / s)
            } => return 0,
            0x0203 if swiftui::is_canvas(v) => return viewproc(hwnd, win::WM_LBUTTONDOWN, wp, lp),
            0x0087 if swiftui::is_canvas(v) => return 1, // WM_GETDLGCODE: arrow keys
            win::WM_LBUTTONDOWN | win::WM_LBUTTONUP | win::WM_MOUSEMOVE | 0x02A3 if swiftui::is_canvas(v) => {
                let s = win::scale_of(hw);
                let phase = match msg {
                    win::WM_LBUTTONDOWN => 0,
                    win::WM_LBUTTONUP => 2,
                    win::WM_MOUSEMOVE => 1,
                    _ => 3,
                };
                if phase == 1 {
                    let mut t = windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT { cbSize: std::mem::size_of::<windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32, dwFlags: windows_sys::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut t);
                }
                if phase == 0 {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                }
                if phase == 2 {
                    ReleaseCapture();
                }
                swiftui::mouse(v, phase, (lp & 0xFFFF) as i16 as f64 / s, ((lp >> 16) & 0xFFFF) as i16 as f64 / s);
                return 0;
            }
            win::WM_LBUTTONDOWN | 0x0203 => {
                SetCapture(hwnd);
                mouse_event(v, 1, lp, clicks(hw, lp));
                ctl_mouse(v, hw, 0, lp);
                return 0;
            }
            win::WM_LBUTTONUP => {
                ReleaseCapture();
                mouse_event(v, 2, lp, 1);
                ctl_mouse(v, hw, 2, lp);
                more::released(v, (lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                return 0;
            }
            win::WM_MOUSEMOVE if wp & 1 != 0 => {
                mouse_event(v, 6, lp, 0);
                ctl_mouse(v, hw, 1, lp);
                return 0;
            }
            win::WM_RBUTTONDOWN => {
                mouse_event(v, 3, lp, 1);
                more::popup(vread(v, |d| d.menu), v);
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn paint_view(v: Id, hw: Hwnd) {
    let (f, flipped, w, off) = vread(v, |d| (d.frame, d.flipped, d.window, d.off));
    let bg = wread(w, |d| d.bg);
    let s = win::scale_of(hw);
    // SAFETY: standard double-buffered WM_PAINT handling of our own window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(h(hw), &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(h(hw), &mut rc);
        if let Some((id, mem)) = quartz::begin(rc.right, rc.bottom, s, f.h, flipped) {
            quartz::shift(id, -off.0 * s, -off.1 * s);
            let bgb = match bg {
                Some(c) => brush(c) as HBRUSH,
                None => GetSysColorBrush(win::COLOR_BTNFACE),
            };
            FillRect(mem as HDC, &rc, bgb);
            more::paint_behind(v, mem, s);
            let dx = vread(v, |d| if d.kind == Kind::TextField { d.draw_dx } else { 0.0 });
            more::paint_simple(v, mem, (dx * s).round() as i32, 0, s);
            swiftui::paint(v, mem, s);
            if vread(v, |d| d.kind == Kind::TextView) || guest_implements(v, sel!("drawRect:")) || guest_implements(v, sel!("drawHashMarksAndLabelsInRect:")) {
                let (vw, vh) = (rc.right as f64 / s, rc.bottom as f64 / s);
                let seen = if off == (0.0, 0.0) && vw + 1.0 >= f.w && vh + 1.0 >= f.h {
                    Rect { x: 0.0, y: 0.0, w: f.w, h: f.h }
                } else {
                    Rect { x: off.0, y: if flipped { off.1 } else { f.h - off.1 - vh }, w: vw, h: vh }
                };
                send_v_rect(v, sel!("drawRect:"), seen);
            } else {
                super::split::draw_cell(v);
            }
            quartz::end(id, |dc| {
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, dc as HDC, 0, 0, SRCCOPY);
            });
        }
        EndPaint(h(hw), &ps);
    }
    if vread(v, |d| d.kind == Kind::TextView) {
        extra::textview::place_caret(v);
    }
}

// ---------------------------------------------------------------- drawing (NSColor/NSBezierPath/NSRectFill)

pub extern "sysv64" fn rect_fill(r: Rect) {
    with_ctx(|g| g.fill_rect_px(r));
}
extern "sysv64" fn rect_fill_op(r: Rect, op: u64) {
    // NSCompositingOperation → CGBlendMode
    const CG: [u32; 16] = [16, 17, 0, 18, 19, 20, 21, 22, 23, 24, 25, 26, 0, 27, 1, 2];
    let m = CG.get(op as usize).copied().unwrap_or(if (16..28).contains(&op) { op as u32 - 13 } else { 0 });
    with_ctx(|g| g.fill_rect_mixed(r, m));
}
extern "sysv64" fn frame_rect_w(r: Rect, width: f64) {
    with_ctx(|g| {
        let t = width.max(1.0 / g.scale());
        for e in [Rect { h: t, ..r }, Rect { y: r.y + r.h - t, h: t, ..r }, Rect { w: t, ..r }, Rect { x: r.x + r.w - t, w: t, ..r }] {
            g.fill_rect_px(e);
        }
    });
}
extern "sysv64" fn frame_rect(r: Rect) {
    frame_rect_w(r, 1.0)
}

fn path_ops(o: Id) -> (Vec<PathOp>, f64) {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Path(p)) => (p.ops.clone(), p.width),
        _ => (Vec::new(), 1.0),
    })
}

fn render_path(o: Id, fill: bool) {
    let (ops, width) = path_ops(o);
    with_ctx(|g| if fill { g.fill_ops(&ops) } else { g.stroke_ops(&ops, width) });
}

fn new_path(ops: Vec<PathOp>) -> Id {
    let o = create_instance(host_class("NSBezierPath"), 0);
    rt(|r| r.payload.insert(o, Payload::Path(Box::new(PathData { ops, width: 1.0 }))));
    ar(o)
}
fn path_push(o: Id, op: PathOp) {
    rt(|r| {
        let p = r.payload.entry(o).or_insert_with(|| Payload::Path(Box::new(PathData { ops: Vec::new(), width: 1.0 })));
        if let Payload::Path(p) = p {
            p.ops.push(op);
        }
    });
}
extern "sysv64" fn bp_cls_path(_c: usize, _s: Sel) -> Id {
    new_path(Vec::new())
}
extern "sysv64" fn bp_cls_rect(_c: usize, _s: Sel, r: Rect) -> Id {
    new_path(vec![PathOp::Rect(r)])
}
extern "sysv64" fn bp_cls_oval(_c: usize, _s: Sel, r: Rect) -> Id {
    new_path(vec![PathOp::Oval(r)])
}
extern "sysv64" fn bp_cls_round(_c: usize, _s: Sel, r: Rect, rx: f64, ry: f64) -> Id {
    new_path(vec![PathOp::Round(r, rx, ry)])
}
extern "sysv64" fn bp_cls_fill_rect(_c: usize, _s: Sel, r: Rect) {
    rect_fill(r)
}
extern "sysv64" fn bp_cls_stroke_rect(c: usize, s: Sel, r: Rect) {
    let p = bp_cls_rect(c, s, r);
    render_path(p, false);
}
extern "sysv64" fn bp_cls_stroke_line(c: usize, s: Sel, a: Point, b: Point) {
    let p = bp_cls_path(c, s);
    path_push(p, PathOp::Move(a));
    path_push(p, PathOp::Line(b));
    render_path(p, false);
}
extern "sysv64" fn bp_move(o: Id, _s: Sel, p: Point) {
    path_push(o, PathOp::Move(p))
}
extern "sysv64" fn bp_line(o: Id, _s: Sel, p: Point) {
    path_push(o, PathOp::Line(p))
}
extern "sysv64" fn bp_close(o: Id, _s: Sel) {
    path_push(o, PathOp::Close)
}
extern "sysv64" fn bp_append_rect(o: Id, _s: Sel, r: Rect) {
    path_push(o, PathOp::Rect(r))
}
extern "sysv64" fn bp_append_oval(o: Id, _s: Sel, r: Rect) {
    path_push(o, PathOp::Oval(r))
}
extern "sysv64" fn bp_fill(o: Id, _s: Sel) {
    render_path(o, true)
}
extern "sysv64" fn bp_stroke(o: Id, _s: Sel) {
    render_path(o, false)
}
extern "sysv64" fn bp_set_width(o: Id, _s: Sel, w: f64) {
    rt(|r| {
        if let Some(Payload::Path(p)) = r.payload.get_mut(&o) {
            p.width = w;
        }
    });
}
extern "sysv64" fn bp_width(o: Id, _s: Sel) -> f64 {
    path_ops(o).1
}

fn attr_lookup(attrs: Id, key: &str) -> Id {
    if attrs == 0 {
        return 0;
    }
    dict_entries(attrs).into_iter().find(|(k, _)| nsstr(*k) == key).map(|e| e.1).unwrap_or(0)
}
fn text_attrs(attrs: Id) -> (FontSpec, [f64; 4]) {
    let f = attr_lookup(attrs, "NSFontAttributeName");
    let c = attr_lookup(attrs, "NSForegroundColorAttributeName");
    (if f != 0 { font_spec(f) } else { FontSpec { size: 12.0, ..Default::default() } }, color_of(c).unwrap_or([0.0, 0.0, 0.0, 1.0]))
}
fn draw_text(text: &str, r: Rect, attrs: Id, wrap: bool) {
    let (font, color) = text_attrs(attrs);
    let (tw, th) = win::measure(text, font.size, font.bold, font.mono);
    let align = match extra::attr_align(attrs) {
        1 => DT_RIGHT,
        2 => DT_CENTER,
        _ => 0,
    };
    let r = if wrap { r } else { Rect { w: tw + 2.0, h: th, ..r } };
    with_ctx(|g| {
        let rc = g.px_rect(r);
        let w = wide(text);
        g.clip_gdi(true);
        // SAFETY: text drawing into the active paint DC; font restored afterwards.
        unsafe {
            let hdc = g.hdc as HDC;
            let of = SelectObject(hdc, win::font(font.size, font.bold, font.mono, g.scale()) as HGDIOBJ);
            SetBkMode(hdc, 1);
            SetTextColor(hdc, win::rgb(color));
            let mut rc = rc;
            DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rc, if wrap { 0x10 | 0x800 | align } else { 0x20 | 0x800 | 0x100 });
            SelectObject(hdc, of);
        }
        g.clip_gdi(false);
    });
}
extern "sysv64" fn s_draw_at(o: Id, _s: Sel, p: Point, attrs: Id) {
    let t = nsstr(o);
    let (font, _) = text_attrs(attrs);
    let (_, th) = win::measure(&t, font.size, font.bold, font.mono);
    // Cocoa: the point is the top-left (flipped) / bottom-left (unflipped) of the text box
    draw_text(&t, Rect { x: p.x, y: p.y, w: 0.0, h: th }, attrs, false);
}
extern "sysv64" fn s_draw_in(o: Id, _s: Sel, r: Rect, attrs: Id) {
    draw_text(&nsstr(o), r, attrs, true)
}
extern "sysv64" fn s_size_with(o: Id, _s: Sel, attrs: Id) -> Size {
    let (font, _) = text_attrs(attrs);
    let (w, hh) = win::measure(&nsstr(o), font.size, font.bold, font.mono);
    Size { w, h: hh }
}

// ---------------------------------------------------------------- NSEvent

fn event(o: Id) -> EventData {
    rt(|r| match r.payload.get(&o) {
        Some(Payload::Event(e)) => *e,
        _ => EventData::default(),
    })
}
extern "sysv64" fn ev_location(o: Id, _s: Sel) -> Point {
    event(o).loc
}
extern "sysv64" fn ev_type(o: Id, _s: Sel) -> u64 {
    event(o).kind
}
extern "sysv64" fn ev_clicks(o: Id, _s: Sel) -> i64 {
    event(o).clicks
}
extern "sysv64" fn ev_mods(o: Id, _s: Sel) -> u64 {
    event(o).mods
}
extern "sysv64" fn ev_window(o: Id, _s: Sel) -> Id {
    event(o).window
}

// ---------------------------------------------------------------- NSMenu / NSMenuItem

extern "sysv64" fn mn_init_title(o: Id, _s: Sel, t: Id) -> Id {
    let t = nsstr(t);
    rt(|r| r.payload.insert(o, Payload::Menu(Box::new(MenuData { title: t, items: Vec::new() }))));
    o
}
extern "sysv64" fn mn_init(o: Id, _s: Sel) -> Id {
    rt(|r| r.payload.insert(o, Payload::Menu(Box::new(MenuData { title: String::new(), items: Vec::new() }))));
    o
}
extern "sysv64" fn mn_add_item(o: Id, _s: Sel, item: Id) {
    if item == 0 {
        return;
    }
    retain(item);
    mwrite(o, |m| m.items.push(item));
    menu_changed();
}
extern "sysv64" fn mn_insert_item(o: Id, _s: Sel, item: Id, at: i64) {
    if item == 0 {
        return;
    }
    retain(item);
    mwrite(o, |m| {
        let i = (at.max(0) as usize).min(m.items.len());
        m.items.insert(i, item)
    });
    menu_changed();
}
extern "sysv64" fn mn_add_with_title(o: Id, _s: Sel, t: Id, a: Sel, k: Id) -> Id {
    let item = send0(host_class("NSMenuItem"), sel!("alloc"));
    let item = mi_init_full(item, 0, t, a, k);
    mwrite(o, |m| m.items.push(item));
    menu_changed();
    item
}
extern "sysv64" fn mn_remove_item(o: Id, _s: Sel, item: Id) {
    let found = mwrite(o, |m| {
        let n = m.items.len();
        m.items.retain(|&x| x != item);
        n != m.items.len()
    });
    if found {
        release(item);
        menu_changed();
    }
}
extern "sysv64" fn mn_remove_at(o: Id, s: Sel, at: i64) {
    let item = mread(o, |m| m.items.get(at.max(0) as usize).copied()).unwrap_or(0);
    mn_remove_item(o, s, item)
}
extern "sysv64" fn mn_remove_all(o: Id, _s: Sel) {
    let items = mwrite(o, |m| std::mem::take(&mut m.items));
    for i in items {
        release(i);
    }
    menu_changed();
}
extern "sysv64" fn mn_items(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&mread(o, |m| m.items.clone())))
}
extern "sysv64" fn mn_count(o: Id, _s: Sel) -> i64 {
    mread(o, |m| m.items.len()) as i64
}
extern "sysv64" fn mn_item_at(o: Id, _s: Sel, i: i64) -> Id {
    mread(o, |m| m.items.get(i.max(0) as usize).copied()).unwrap_or(0)
}
extern "sysv64" fn mn_item_with_title(o: Id, _s: Sel, t: Id) -> Id {
    let t = nsstr(t);
    mread(o, |m| m.items.clone()).into_iter().find(|&i| iread(i, |d| d.title == t)).unwrap_or(0)
}
extern "sysv64" fn mn_item_with_tag(o: Id, _s: Sel, tag: i64) -> Id {
    mread(o, |m| m.items.clone()).into_iter().find(|&i| iread(i, |d| d.tag == tag)).unwrap_or(0)
}
extern "sysv64" fn mn_title(o: Id, _s: Sel) -> Id {
    str_ar(&mread(o, |m| m.title.clone()))
}
extern "sysv64" fn mn_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    mwrite(o, |m| m.title = t);
    menu_changed();
}
extern "sysv64" fn mn_set_submenu_for(_o: Id, _s: Sel, sub: Id, item: Id) {
    mi_set_submenu(item, 0, sub)
}

fn mi_init_full(o: Id, _s: Sel, t: Id, a: Sel, k: Id) -> Id {
    let mut d = new_item_data();
    d.title = nsstr(t);
    d.action = a;
    d.key = nsstr(k);
    rt(|r| r.payload.insert(o, Payload::MenuItem(Box::new(d))));
    o
}
extern "sysv64" fn mi_init_title(o: Id, s: Sel, t: Id, a: Sel, k: Id) -> Id {
    mi_init_full(o, s, t, a, k)
}
extern "sysv64" fn mi_init(o: Id, _s: Sel) -> Id {
    rt(|r| r.payload.insert(o, Payload::MenuItem(Box::new(new_item_data()))));
    o
}
extern "sysv64" fn mi_cls_separator(cls: usize, _s: Sel) -> Id {
    let o = create_instance(cls, 0);
    let mut d = new_item_data();
    d.separator = true;
    rt(|r| r.payload.insert(o, Payload::MenuItem(Box::new(d))));
    ar(o)
}
extern "sysv64" fn mi_title(o: Id, _s: Sel) -> Id {
    str_ar(&iread(o, |d| d.title.clone()))
}
extern "sysv64" fn mi_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    iwrite(o, |d| d.title = t);
    menu_changed();
}
extern "sysv64" fn mi_action(o: Id, _s: Sel) -> Sel {
    iread(o, |d| d.action)
}
extern "sysv64" fn mi_set_action(o: Id, _s: Sel, a: Sel) {
    iwrite(o, |d| d.action = a);
}
extern "sysv64" fn mi_target(o: Id, _s: Sel) -> Id {
    iread(o, |d| d.target)
}
extern "sysv64" fn mi_set_target(o: Id, _s: Sel, t: Id) {
    iwrite(o, |d| d.target = t);
}
extern "sysv64" fn mi_key(o: Id, _s: Sel) -> Id {
    str_ar(&iread(o, |d| d.key.clone()))
}
extern "sysv64" fn mi_set_key(o: Id, _s: Sel, k: Id) {
    let k = nsstr(k);
    iwrite(o, |d| d.key = k);
    menu_changed();
}
extern "sysv64" fn mi_set_mods(o: Id, _s: Sel, m: u64) {
    iwrite(o, |d| d.mods = m);
    menu_changed();
}
extern "sysv64" fn mi_submenu(o: Id, _s: Sel) -> Id {
    iread(o, |d| d.submenu)
}
extern "sysv64" fn mi_set_submenu(o: Id, _s: Sel, m: Id) {
    retain(m);
    let old = iwrite(o, |d| std::mem::replace(&mut d.submenu, m));
    release(old);
    menu_changed();
}
extern "sysv64" fn mi_has_submenu(o: Id, _s: Sel) -> i8 {
    (iread(o, |d| d.submenu) != 0) as i8
}
extern "sysv64" fn mi_tag(o: Id, _s: Sel) -> i64 {
    iread(o, |d| d.tag)
}
extern "sysv64" fn mi_set_tag(o: Id, _s: Sel, t: i64) {
    iwrite(o, |d| d.tag = t);
}
extern "sysv64" fn mi_enabled(o: Id, _s: Sel) -> i8 {
    iread(o, |d| d.enabled) as i8
}
extern "sysv64" fn mi_set_enabled(o: Id, _s: Sel, b: u64) {
    iwrite(o, |d| d.enabled = b & 0xFF != 0);
    menu_changed();
}
extern "sysv64" fn mi_state(o: Id, _s: Sel) -> i64 {
    iread(o, |d| d.state)
}
extern "sysv64" fn mi_set_state(o: Id, _s: Sel, st: i64) {
    iwrite(o, |d| d.state = st);
    menu_changed();
}
extern "sysv64" fn mi_represented(o: Id, _s: Sel) -> Id {
    iread(o, |d| d.represented)
}
extern "sysv64" fn mi_set_represented(o: Id, _s: Sel, x: Id) {
    retain(x);
    let old = iwrite(o, |d| std::mem::replace(&mut d.represented, x));
    release(old);
}
extern "sysv64" fn mi_is_separator(o: Id, _s: Sel) -> i8 {
    iread(o, |d| d.separator) as i8
}
extern "sysv64" fn mi_set_hidden(o: Id, _s: Sel, b: u64) {
    iwrite(o, |d| d.hidden = b & 0xFF != 0);
    menu_changed();
}

fn perform_item(item: Id) {
    let (action, target, enabled) = iread(item, |d| (d.action, d.target, d.enabled));
    if action != 0 && enabled {
        send_action(action, target, item);
    }
}

fn accel_text(key: &str, mods: u64) -> Option<(String, u8, u16)> {
    let c = key.chars().next()?;
    let mut flags = win::FVIRTKEY;
    let mut label = String::new();
    if mods & (1 << 20) != 0 || mods & (1 << 18) != 0 {
        flags |= win::FCONTROL;
        label += "Strg+";
    }
    if mods & (1 << 19) != 0 {
        flags |= win::FALT;
        label += "Alt+";
    }
    let shift = mods & (1 << 17) != 0 || c.is_uppercase();
    if shift {
        flags |= win::FSHIFT;
        label += "Umschalt+";
    }
    let (vk, name) = match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' => (c.to_ascii_uppercase() as u16, c.to_ascii_uppercase().to_string()),
        ',' => (0xBC, ",".into()),
        '.' => (0xBE, ".".into()),
        '+' | '=' => (0xBB, "+".into()),
        '-' => (0xBD, "-".into()),
        '\r' => (0x0D, "Eingabe".into()),
        '\u{1b}' => (0x1B, "Esc".into()),
        '\u{8}' | '\u{7f}' => (0x2E, "Entf".into()),
        _ => return None,
    };
    Some((label + &name, flags, vk))
}

/// Win32 popup menu for an NSMenu.
fn popup_menu(menu: Id, accels: &mut Vec<ACCEL>, depth: u32) -> usize {
    // SAFETY: creating and filling a menu we own.
    let hm = unsafe { CreatePopupMenu() } as usize;
    if depth > 16 {
        return hm;
    }
    for item in mread(menu, |m| m.items.clone()) {
        let (title, sep, sub, key, mods, enabled, state, hidden, mut cmd) =
            iread(item, |d| (d.title.clone(), d.separator, d.submenu, d.key.clone(), d.mods, d.enabled, d.state, d.hidden, d.cmd));
        if hidden {
            continue;
        }
        // SAFETY: appending to our own menu.
        unsafe {
            if sep {
                AppendMenuW(hm as HMENU, win::MF_SEPARATOR, 0, std::ptr::null());
                continue;
            }
            if sub != 0 {
                let p = popup_menu(sub, accels, depth + 1);
                AppendMenuW(hm as HMENU, win::MF_POPUP, p, wide(&title).as_ptr());
                continue;
            }
            if cmd == 0 {
                cmd = app(|a| {
                    a.next_cmd = a.next_cmd.wrapping_add(1).max(1000);
                    a.next_cmd
                });
                iwrite(item, |d| d.cmd = cmd);
            }
            app(|a| a.cmds.insert(cmd, item));
            let mut text = title.replace('&', "&&");
            if let Some((label, flags, vk)) = accel_text(&key, mods) {
                text = format!("{text}\t{label}");
                accels.push(ACCEL { fVirt: flags, key: vk, cmd });
            }
            let mut f = 0;
            if !enabled {
                f |= win::MF_GRAYED;
            }
            if state != 0 {
                f |= win::MF_CHECKED;
            }
            AppendMenuW(hm as HMENU, f, cmd as usize, wide(&text).as_ptr());
        }
    }
    hm
}

/// Build the Win32 menu bar for the main menu. Returns (menu, accelerators).
fn build_menu_bar() -> (usize, Vec<ACCEL>) {
    let main = app(|a| a.main_menu);
    if main == 0 {
        return (0, Vec::new());
    }
    let mut accels = Vec::new();
    let name = app_name();
    // SAFETY: creating our own menu bar.
    let bar = unsafe { CreateMenu() } as usize;
    for (i, item) in mread(main, |m| m.items.clone()).into_iter().enumerate() {
        let (title, sub, hidden) = iread(item, |d| (d.title.clone(), d.submenu, d.hidden));
        if sub == 0 || hidden {
            continue;
        }
        let sub_title = mread(sub, |m| m.title.clone());
        let label = if i == 0 {
            // the application menu shows the app name on macOS
            name.clone()
        } else if !sub_title.is_empty() {
            sub_title
        } else {
            title
        };
        let p = popup_menu(sub, &mut accels, 1);
        // SAFETY: appending to our own menu bar.
        unsafe { AppendMenuW(bar as HMENU, win::MF_POPUP, p, wide(&label.replace('&', "&&")).as_ptr()) };
    }
    (bar, accels)
}

fn attach_menu(w: Id) {
    let hwnd = wread(w, |d| d.hwnd);
    if hwnd == 0 || app(|a| a.main_menu) == 0 || foundation::info_flag("LSUIElement") {
        return;
    }
    let (bar, _) = build_menu_bar();
    let old_has = wread(w, |d| d.has_menu);
    // SetMenu shrinks the client area (WM_SIZE); Cocoa keeps the content size instead.
    let saved = wread(w, |d| d.frame);
    // SAFETY: own window and freshly built menu; the previous menu is destroyed.
    unsafe {
        let old = GetMenu(h(hwnd));
        SetMenu(h(hwnd), bar as HMENU);
        if !old.is_null() {
            DestroyMenu(old);
        }
        DrawMenuBar(h(hwnd));
    }
    let old = wwrite(w, |d| {
        d.has_menu = true;
        let o = Size { w: d.frame.w, h: d.frame.h };
        d.frame = saved;
        o
    });
    if !old_has {
        place_window(w);
    }
    sync_content(w, old);
}

fn refresh_menus() {
    let (bar, accels) = build_menu_bar();
    // SAFETY: the probe menu is only used to compute accelerators; destroy it.
    unsafe {
        if bar != 0 {
            DestroyMenu(bar as HMENU);
        }
    }
    let old = app(|a| std::mem::replace(&mut a.accel, 0));
    if old != 0 {
        // SAFETY: accelerator table we created.
        unsafe { DestroyAcceleratorTable(old as HACCEL) };
    }
    if !accels.is_empty() {
        // SAFETY: valid ACCEL array.
        let t = unsafe { CreateAcceleratorTableW(accels.as_ptr(), accels.len() as i32) } as usize;
        app(|a| a.accel = t);
    }
    for w in app(|a| a.windows.clone()) {
        if wread(w, |d| d.visible || d.has_menu) {
            attach_menu(w);
        }
    }
}

// ---------------------------------------------------------------- NSFont / NSColor / NSScreen

pub fn font_spec(f: Id) -> FontSpec {
    rt(|r| match r.payload.get(&f) {
        Some(Payload::Font(s)) => *s,
        _ => FontSpec::default(),
    })
}
fn new_font_ar(s: FontSpec) -> Id {
    let o = create_instance(host_class("NSFont"), 0);
    rt(|r| r.payload.insert(o, Payload::Font(s)));
    ar(o)
}
fn fsize(s: f64) -> f64 {
    if s <= 0.0 { 13.0 } else { s }
}
extern "sysv64" fn f_system(_c: usize, _s: Sel, size: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), ..Default::default() })
}
extern "sysv64" fn f_bold(_c: usize, _s: Sel, size: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), bold: true, mono: false })
}
extern "sysv64" fn f_system_weight(_c: usize, _s: Sel, size: f64, weight: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), bold: weight >= 0.3, mono: false })
}
extern "sysv64" fn f_mono(_c: usize, _s: Sel, size: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), bold: false, mono: true })
}
extern "sysv64" fn f_mono_weight(_c: usize, _s: Sel, size: f64, weight: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), bold: weight >= 0.3, mono: true })
}
extern "sysv64" fn f_digits(_c: usize, _s: Sel, size: f64, weight: f64) -> Id {
    new_font_ar(FontSpec { size: fsize(size), bold: weight >= 0.3, mono: false })
}
extern "sysv64" fn f_named(_c: usize, _s: Sel, name: Id, size: f64) -> Id {
    let n = nsstr(name).to_ascii_lowercase();
    new_font_ar(FontSpec {
        size: fsize(size),
        bold: n.contains("bold"),
        mono: n.contains("mono") || n.contains("courier") || n.contains("menlo") || n.contains("monaco"),
    })
}
extern "sysv64" fn f_system_size(_c: usize, _s: Sel) -> f64 {
    13.0
}
extern "sysv64" fn f_small_size(_c: usize, _s: Sel) -> f64 {
    11.0
}
extern "sysv64" fn f_point_size(o: Id, _s: Sel) -> f64 {
    font_spec(o).size
}
extern "sysv64" fn f_name(o: Id, _s: Sel) -> Id {
    let s = font_spec(o);
    str_ar(if s.mono { "Consolas" } else if s.bold { "Segoe UI Bold" } else { "Segoe UI" })
}

pub fn color_of(c: Id) -> Option<[f64; 4]> {
    rt(|r| match r.payload.get(&c) {
        Some(Payload::Color(x)) => Some(*x),
        _ => None,
    })
}
pub fn new_color_ar(c: [f64; 4]) -> Id {
    let o = create_instance(host_class("NSColor"), 0);
    rt(|r| r.payload.insert(o, Payload::Color(c)));
    ar(o)
}
extern "sysv64" fn col_rgba(_c: usize, _s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
    new_color_ar([r, g, b, a])
}
extern "sysv64" fn col_white(_c: usize, _s: Sel, w: f64, a: f64) -> Id {
    new_color_ar([w, w, w, a])
}
extern "sysv64" fn col_hsba(_c: usize, _s: Sel, hue: f64, sat: f64, bri: f64, a: f64) -> Id {
    let hh = (hue.rem_euclid(1.0)) * 6.0;
    let c = bri * sat;
    let x = c * (1.0 - ((hh % 2.0) - 1.0).abs());
    let (r, g, b) = match hh as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = bri - c;
    new_color_ar([r + m, g + m, b + m, a])
}
macro_rules! named_color {
    ($name:ident, $r:expr, $g:expr, $b:expr, $a:expr) => {
        extern "sysv64" fn $name(_c: usize, _s: Sel) -> Id {
            new_color_ar([$r, $g, $b, $a])
        }
    };
}
named_color!(col_black, 0.0, 0.0, 0.0, 1.0);
named_color!(col_white0, 1.0, 1.0, 1.0, 1.0);
named_color!(col_red, 1.0, 0.0, 0.0, 1.0);
named_color!(col_green, 0.0, 1.0, 0.0, 1.0);
named_color!(col_blue, 0.0, 0.0, 1.0, 1.0);
named_color!(col_gray, 0.5, 0.5, 0.5, 1.0);
named_color!(col_light_gray, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);
named_color!(col_dark_gray, 1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 1.0);
named_color!(col_yellow, 1.0, 1.0, 0.0, 1.0);
named_color!(col_orange, 1.0, 0.5, 0.0, 1.0);
named_color!(col_purple, 0.5, 0.0, 0.5, 1.0);
named_color!(col_brown, 0.6, 0.4, 0.2, 1.0);
named_color!(col_cyan, 0.0, 1.0, 1.0, 1.0);
named_color!(col_magenta, 1.0, 0.0, 1.0, 1.0);
named_color!(col_clear, 0.0, 0.0, 0.0, 0.0);
named_color!(col_sys_red, 1.0, 0.231, 0.188, 1.0);
named_color!(col_sys_green, 0.204, 0.78, 0.349, 1.0);
named_color!(col_sys_blue, 0.0, 0.478, 1.0, 1.0);
named_color!(col_sys_orange, 1.0, 0.584, 0.0, 1.0);
named_color!(col_window_bg, 0.941, 0.941, 0.941, 1.0);
named_color!(col_control_bg, 1.0, 1.0, 1.0, 1.0);
named_color!(col_label, 0.0, 0.0, 0.0, 0.85);
named_color!(col_secondary, 0.0, 0.0, 0.0, 0.5);
named_color!(col_separator, 0.0, 0.0, 0.0, 0.1);
named_color!(col_selection, 0.0, 0.47, 0.84, 1.0);
extern "sysv64" fn col_set(o: Id, _s: Sel) {
    let c = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    with_ctx(|g| {
        g.st.fill = c;
        g.st.stroke = c;
    });
}
extern "sysv64" fn col_set_fill(o: Id, _s: Sel) {
    let c = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    with_ctx(|g| g.st.fill = c);
}
extern "sysv64" fn col_set_stroke(o: Id, _s: Sel) {
    let c = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    with_ctx(|g| g.st.stroke = c);
}
fn comp(o: Id, i: usize) -> f64 {
    color_of(o).map(|c| c[i]).unwrap_or(0.0)
}
extern "sysv64" fn col_r(o: Id, _s: Sel) -> f64 {
    comp(o, 0)
}
extern "sysv64" fn col_g(o: Id, _s: Sel) -> f64 {
    comp(o, 1)
}
extern "sysv64" fn col_b(o: Id, _s: Sel) -> f64 {
    comp(o, 2)
}
extern "sysv64" fn col_a(o: Id, _s: Sel) -> f64 {
    comp(o, 3)
}
extern "sysv64" fn col_with_alpha(o: Id, _s: Sel, a: f64) -> Id {
    let mut c = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    c[3] = a;
    new_color_ar(c)
}

fn screen_obj() -> Id {
    let s = SCREEN.load(Ordering::SeqCst);
    if s != 0 {
        return s;
    }
    let o = create_instance(host_class("NSScreen"), 0);
    rt(|r| r.rc.remove(&o));
    SCREEN.store(o, Ordering::SeqCst);
    o
}
extern "sysv64" fn sc_main(_c: usize, _s: Sel) -> Id {
    screen_obj()
}
extern "sysv64" fn sc_screens(_c: usize, _s: Sel) -> Id {
    ar(foundation::new_array(&[screen_obj()]))
}
extern "sysv64" fn sc_frame(_o: Id, _s: Sel) -> Rect {
    let (w, hh, _) = win::screen_rects();
    Rect { x: 0.0, y: 0.0, w, h: hh }
}
extern "sysv64" fn sc_visible(_o: Id, _s: Sel) -> Rect {
    let (_, _, wa) = win::screen_rects();
    Rect { x: wa[0], y: wa[1], w: wa[2], h: wa[3] }
}
extern "sysv64" fn sc_scale(_o: Id, _s: Sel) -> f64 {
    win::scale_of(0)
}

// ---------------------------------------------------------------- NSAlert

fn alert_data<R: Default>(o: Id, f: impl FnOnce(&mut AlertData) -> R) -> R {
    rt(|r| {
        let p = r.payload.entry(o).or_insert_with(|| {
            Payload::Alert(Box::new(AlertData { message: String::new(), info: String::new(), buttons: Vec::new(), style: 0, buttons_objs: Vec::new() }))
        });
        match p {
            Payload::Alert(a) => f(a),
            _ => R::default(),
        }
    })
}
extern "sysv64" fn al_init(o: Id, _s: Sel) -> Id {
    alert_data(o, |_| ());
    o
}
extern "sysv64" fn al_set_message(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    alert_data(o, |a| a.message = t);
}
extern "sysv64" fn al_message(o: Id, _s: Sel) -> Id {
    str_ar(&alert_data(o, |a| a.message.clone()))
}
extern "sysv64" fn al_set_info(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    alert_data(o, |a| a.info = t);
}
extern "sysv64" fn al_info(o: Id, _s: Sel) -> Id {
    str_ar(&alert_data(o, |a| a.info.clone()))
}
extern "sysv64" fn al_set_style(o: Id, _s: Sel, st: u64) {
    alert_data(o, |a| a.style = st);
}
extern "sysv64" fn al_add_button(o: Id, _s: Sel, t: Id) -> Id {
    let title = nsstr(t);
    let b = send_id_rect(send0(host_class("NSButton"), sel!("alloc")), sel!("initWithFrame:"), Rect::default());
    vwrite(b, |d| d.text = title.clone());
    alert_data(o, |a| {
        a.buttons.push(title);
        a.buttons_objs.push(b);
    });
    b
}
extern "sysv64" fn al_buttons(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&alert_data(o, |a| a.buttons_objs.clone())))
}
fn show_alert(title: &str, message: &str, info: &str, buttons: &[String], critical: bool) -> usize {
    if test_mode() {
        out_line(&format!("[alert] {message} | {info} | [{}]", buttons.join(", ")));
        return 0;
    }
    let key = app(|a| a.key_window);
    let owner = wread(key, |d| d.hwnd);
    win::alert(owner, title, message, info, buttons, critical)
}
extern "sysv64" fn al_run_modal(o: Id, _s: Sel) -> i64 {
    gui();
    let (m, i, b, st) = alert_data(o, |a| (a.message.clone(), a.info.clone(), a.buttons.clone(), a.style));
    1000 + show_alert(&app_name(), &m, &i, &b, st == 2) as i64
}
extern "sysv64" fn al_begin_sheet(o: Id, s: Sel, _w: Id, _handler: Id) {
    // completion handlers are blocks (not supported): show modally instead
    al_run_modal(o, s);
}

// ---------------------------------------------------------------- timers

unsafe extern "system" fn timer_proc(_h: HWND, _m: u32, id: usize, _t: u32) {
    let Some(t) = app(|a| a.timers.get(&id).copied()) else {
        // SAFETY: stale timer: stop it.
        KillTimer(std::ptr::null_mut(), id);
        return;
    };
    fire_timer(t);
}

fn timer_data<R: Default>(t: Id, f: impl FnOnce(&mut TimerData) -> R) -> R {
    rt(|r| match r.payload.get_mut(&t) {
        Some(Payload::Timer(d)) => f(d),
        _ => R::default(),
    })
}

fn fire_timer(t: Id) {
    let Some((target, s, arg, repeats, perform, block)) = timer_data(t, |d| Some((d.target, d.sel, d.arg, d.repeats, d.perform, d.block))) else { return };
    retain(t);
    if !repeats {
        invalidate_timer(t);
    }
    let token = pool_push();
    if block != 0 {
        // SAFETY: block literal `(block, timer)` copied when the timer was made; its invoke pointer is at +16.
        let f: extern "sysv64" fn(usize, Id) = unsafe { std::mem::transmute(*((block + 16) as *const usize)) };
        f(block, t);
    } else {
        send1(target, s, if perform { arg } else { t });
    }
    pool_pop(token);
    release(t);
}

fn schedule_timer(t: Id) {
    let interval = timer_data(t, |d| d.interval);
    let ms = (interval * 1000.0).round().clamp(1.0, u32::MAX as f64) as u32;
    // SAFETY: thread timer on the guest thread with a valid callback.
    let id = unsafe { SetTimer(std::ptr::null_mut(), 0, ms, Some(timer_proc)) };
    if id == 0 {
        return;
    }
    retain(t);
    timer_data(t, |d| {
        d.id = id;
        d.valid = true;
    });
    app(|a| a.timers.insert(id, t));
}

fn invalidate_timer(t: Id) {
    let id = timer_data(t, |d| {
        let was = d.valid;
        d.valid = false;
        if was { d.id } else { 0 }
    });
    if id != 0 {
        app(|a| a.timers.remove(&id));
        // SAFETY: our thread timer.
        unsafe { KillTimer(std::ptr::null_mut(), id) };
        autorelease(t);
    }
}

fn new_timer(cls: usize, interval: f64, target: Id, s: Sel, arg: Id, repeats: bool, perform: bool) -> Id {
    let t = create_instance(cls, 0);
    retain(target);
    retain(arg);
    rt(|r| {
        r.payload.insert(
            t,
            Payload::Timer(Box::new(TimerData { target, sel: s, arg, interval: interval.max(0.0), repeats, perform, id: 0, valid: false, block: 0 })),
        )
    });
    t
}

extern "sysv64" fn tm_scheduled(cls: usize, _s: Sel, interval: f64, target: Id, s: Sel, info: Id, repeats: u64) -> Id {
    let t = new_timer(cls, interval, target, s, info, repeats & 0xFF != 0, false);
    schedule_timer(t);
    ar(t)
}
extern "sysv64" fn tm_timer(cls: usize, _s: Sel, interval: f64, target: Id, s: Sel, info: Id, repeats: u64) -> Id {
    ar(new_timer(cls, interval, target, s, info, repeats & 0xFF != 0, false))
}
extern "sysv64" fn tm_invalidate(o: Id, _s: Sel) {
    invalidate_timer(o)
}
extern "sysv64" fn tm_is_valid(o: Id, _s: Sel) -> i8 {
    timer_data(o, |d| d.valid) as i8
}
extern "sysv64" fn tm_fire(o: Id, _s: Sel) {
    fire_timer(o)
}
extern "sysv64" fn tm_user_info(o: Id, _s: Sel) -> Id {
    timer_data(o, |d| d.arg)
}
extern "sysv64" fn tm_interval(o: Id, _s: Sel) -> f64 {
    timer_data(o, |d| d.interval)
}
extern "sysv64" fn rl_current(c: usize, _s: Sel) -> Id {
    c
}
extern "sysv64" fn rl_add_timer(_o: Id, _s: Sel, t: Id, _mode: Id) {
    if !timer_data(t, |d| d.valid) {
        schedule_timer(t);
    }
}

/// A timer that is not running yet (autoreleased).
pub fn timer(interval: f64, target: Id, s: Sel, info: Id, repeats: bool) -> Id {
    ar(new_timer(host_class("NSTimer"), interval, target, s, info, repeats, false))
}

/// performSelector:withObject:afterDelay:
pub fn schedule_perform(target: Id, s: Sel, arg: Id, delay: f64) {
    let t = new_timer(host_class("NSTimer"), delay, target, s, arg, false, true);
    schedule_timer(t);
    release(t);
}

// ---------------------------------------------------------------- NSUserDefaults (in memory)

extern "sysv64" fn ud_standard(_c: usize, _s: Sel) -> Id {
    let d = DEFAULTS.load(Ordering::SeqCst);
    if d != 0 {
        return d;
    }
    let o = send0(host_class("NSMutableDictionary"), sel!("new"));
    more::load_defaults(o);
    rt(|r| r.rc.remove(&o));
    // Same object acts as the defaults store: give it the NSUserDefaults class.
    // SAFETY: isa swap between two host classes with identical (isa-only) layout.
    unsafe { *(o as *mut usize) = host_class("NSUserDefaults") };
    DEFAULTS.store(o, Ordering::SeqCst);
    o
}
fn ud_get(o: Id, k: Id) -> Id {
    send1(o, sel!("objectForKey:"), k)
}
fn ud_typed(o: Id, k: Id, class: &str) -> Id {
    let v = ud_get(o, k);
    if v != 0 && send_bool1(v, sel!("isKindOfClass:"), host_class(class)) { v } else { 0 }
}
extern "sysv64" fn ud_array(o: Id, _s: Sel, k: Id) -> Id {
    ud_typed(o, k, "NSArray")
}
extern "sysv64" fn ud_dict(o: Id, _s: Sel, k: Id) -> Id {
    ud_typed(o, k, "NSDictionary")
}
extern "sysv64" fn ud_data(o: Id, _s: Sel, k: Id) -> Id {
    ud_typed(o, k, "NSData")
}
extern "sysv64" fn ud_integer(o: Id, _s: Sel, k: Id) -> i64 {
    let v = ud_get(o, k);
    if v == 0 { 0 } else { send_i64_0(v, sel!("integerValue")) }
}
extern "sysv64" fn ud_bool(o: Id, _s: Sel, k: Id) -> i8 {
    let v = ud_get(o, k);
    (v != 0 && send_bool0(v, sel!("boolValue"))) as i8
}
extern "sysv64" fn ud_double(o: Id, _s: Sel, k: Id) -> f64 {
    let v = ud_get(o, k);
    if v == 0 { 0.0 } else { send_f64_0(v, sel!("doubleValue")) }
}
extern "sysv64" fn ud_string(o: Id, _s: Sel, k: Id) -> Id {
    let v = ud_get(o, k);
    if foundation::is_str(v) { v } else { 0 }
}
extern "sysv64" fn ud_set_integer(o: Id, _s: Sel, v: i64, k: Id) {
    send2(o, sel!("setObject:forKey:"), foundation::num_ar(foundation::Num::I(v)), k);
}
extern "sysv64" fn ud_set_bool(o: Id, _s: Sel, v: u64, k: Id) {
    send2(o, sel!("setObject:forKey:"), foundation::num_ar(foundation::Num::B(v & 0xFF != 0)), k);
}
extern "sysv64" fn ud_set_double(o: Id, _s: Sel, v: f64, k: Id) {
    send2(o, sel!("setObject:forKey:"), foundation::num_ar(foundation::Num::D(v)), k);
}
extern "sysv64" fn ud_register(_o: Id, _s: Sel, d: Id) {
    more::register_defaults(d);
}

// ---------------------------------------------------------------- test hook: scripted GUI

fn start_script() {
    if !test_mode() {
        return;
    }
    let step = std::env::var("MACHDOCK_GUI_STEP_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(40u32);
    let timeout = std::env::var("MACHDOCK_GUI_TIMEOUT_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(15_000u32);
    // SAFETY: thread timers on the guest thread.
    unsafe {
        SetTimer(std::ptr::null_mut(), 0, step, Some(script_tick));
        SetTimer(std::ptr::null_mut(), 0, timeout, Some(script_timeout));
    }
}

unsafe extern "system" fn script_timeout(_h: HWND, _m: u32, _id: usize, _t: u32) {
    out_line("[script] Zeitüberschreitung");
    shims::misc::s_exit(124)
}

unsafe extern "system" fn script_tick(_h: HWND, _m: u32, id: usize, _t: u32) {
    let step = app(|a| {
        if a.script_pause.is_some_and(|t| std::time::Instant::now() < t) {
            return None;
        }
        a.script_pause = None;
        let s = a.script.get(a.script_pos).cloned();
        a.script_pos += 1;
        Some(s)
    });
    let Some(step) = step else { return };
    let Some(step) = step else {
        KillTimer(std::ptr::null_mut(), id);
        return;
    };
    run_step(&step);
}

fn all_views() -> Vec<(Id, Id)> {
    let mut out = Vec::new();
    for w in app(|a| a.windows.clone()) {
        let mut stack = wread(w, |d| vec![d.content, d.toolbar_view]);
        while let Some(v) = stack.pop() {
            if v == 0 {
                continue;
            }
            out.push((w, v));
            let subs = vread(v, |d| d.subviews.clone());
            stack.extend(subs.into_iter().rev());
        }
    }
    out
}

fn run_step(step: &str) {
    let (cmd, arg) = step.split_once(':').unwrap_or((step, ""));
    match cmd {
        "dump" => dump(),
        "click" => {
            let target = all_views().into_iter().find(|&(_, v)| vread(v, |d| d.kind == Kind::Button && !d.hidden && d.text == arg));
            match target {
                Some((w, v)) => {
                    let (hwnd, t) = vread(v, |d| (d.hwnd, d.btn_type));
                    let parent = wread(w, |d| d.hwnd);
                    if hwnd != 0 && parent != 0 {
                        // SAFETY: simulate the notification a real click produces.
                        unsafe {
                            if matches!(t, 1 | 2 | 3 | 6) {
                                let cur = SendMessageW(h(hwnd), win::BM_GETCHECK, 0, 0) == 1;
                                SendMessageW(h(hwnd), win::BM_SETCHECK, (!cur) as usize, 0);
                            }
                            let id = GetDlgCtrlID(h(hwnd)) as usize;
                            SendMessageW(h(parent), win::WM_COMMAND, id | ((win::BN_CLICKED as usize) << 16), hwnd as isize);
                        }
                    } else {
                        click_control(v, true);
                    }
                }
                None => out_line(&format!("[script] Knopf „{arg}“ nicht gefunden")),
            }
        }
        "type" | "enter" => {
            let (idx, text) = arg.split_once('=').unwrap_or((arg, ""));
            let idx: usize = idx.trim().parse().unwrap_or(0);
            let fields: Vec<Id> = all_views().into_iter().map(|e| e.1).filter(|&v| vread(v, |d| d.kind == Kind::TextField && is_edit(d))).collect();
            match fields.get(idx) {
                Some(&f) if cmd == "type" => {
                    let hw = vread(f, |d| d.hwnd);
                    if hw != 0 {
                        win::set_text(hw, text);
                    } else {
                        set_control_text(f, text);
                    }
                }
                Some(&f) if swiftui::field_enter(f) => {}
                Some(&f) => click_control(f, false),
                None if let Some(v) = all_views().into_iter().map(|e| e.1).filter(|&v| vread(v, |d| d.kind == Kind::TextView)).nth(idx - fields.len()) => {
                    extra::textview::script_type(v, &if cmd == "type" { text.replace("\\n", "\n") } else { "\n".into() })
                }
                None => out_line(&format!("[script] Textfeld {idx} nicht gefunden")),
            }
        }
        "menu" => {
            fn find(menu: Id, t: &str, depth: u32) -> Id {
                if depth > 16 {
                    return 0;
                }
                for i in mread(menu, |m| m.items.clone()) {
                    let (title, sub) = iread(i, |d| (d.title.clone(), d.submenu));
                    if title == t && sub == 0 {
                        return i;
                    }
                    if sub != 0 {
                        let r = find(sub, t, depth + 1);
                        if r != 0 {
                            return r;
                        }
                    }
                }
                0
            }
            let item = match find(app(|a| a.main_menu), arg, 0) {
                0 => find(more::last_popup(), arg, 0),
                i => i,
            };
            if item == 0 {
                out_line(&format!("[script] Menüeintrag „{arg}“ nicht gefunden"));
                return;
            }
            let cmd_id = iread(item, |d| d.cmd);
            let w = app(|a| a.windows.iter().copied().find(|&w| wread(w, |d| d.visible)));
            let hwnd = w.map(|w| wread(w, |d| d.hwnd)).unwrap_or(0);
            if cmd_id != 0 && hwnd != 0 {
                // SAFETY: the same WM_COMMAND a menu click produces.
                unsafe { SendMessageW(h(hwnd), win::WM_COMMAND, cmd_id as usize, 0) };
            } else {
                perform_item(item);
            }
        }
        "close" => {
            let w = app(|a| a.windows.iter().copied().find(|&w| wread(w, |d| d.visible)));
            if let Some(w) = w {
                let hwnd = wread(w, |d| d.hwnd);
                // SAFETY: same message as the title-bar close button.
                unsafe { SendMessageW(h(hwnd), win::WM_CLOSE, 0, 0) };
            }
        }
        "quit" => {
            send1(NSAPP.get(), sel!("terminate:"), 0);
        }
        "segment" | "select" | "tray" | "shot" | "key" | "views" => more::script(cmd, arg),
        "hit" | "hover" | "pick" => swiftui::script(cmd, arg),
        "slide" | "step" | "row" | "tab" | "wheel" | "scroll" | "drag" | "press" => extra::script(cmd, arg),
        "mods" => FORCED_MODS.store(arg.trim().parse().map_or(0, |b: u32| 1usize << b), Ordering::SeqCst),
        "echo" => out_line(arg),
        "wait" => {
            let ms = arg.trim().parse().unwrap_or(500u64);
            app(|a| a.script_pause = Some(std::time::Instant::now() + std::time::Duration::from_millis(ms)));
        }
        _ => {}
    }
}

fn fmt_rect(r: Rect) -> String {
    let n = |v: f64| fmt_double(v);
    format!("({}, {}, {}, {})", n(r.x), n(r.y), n(r.w), n(r.h))
}

/// Print the window / view / menu tree to stdout.
pub fn dump() {
    for w in app(|a| a.windows.clone()) {
        let (title, frame, visible, content) = wread(w, |d| (d.title.clone(), d.frame, d.visible, d.content));
        out_line(&format!(
            "window \"{title}\" {}x{} {}",
            fmt_double(frame.w),
            fmt_double(frame.h),
            if visible { "sichtbar" } else { "versteckt" }
        ));
        fn walk(v: Id, depth: usize) {
            if v == 0 || depth > 64 {
                return;
            }
            let cls = class_name(class_of(v));
            let text = control_text(v);
            let (kind, f, btn_type, edit, enabled, hidden, subs, state) =
                vread(v, |d| Some((d.kind, d.frame, d.btn_type, is_edit(d), d.enabled, d.hidden, d.subviews.clone(), d.state))).unwrap_or((
                    Kind::Plain,
                    Rect::default(),
                    0,
                    false,
                    true,
                    false,
                    Vec::new(),
                    0,
                ));
            let what = match kind {
                Kind::Button => match btn_type {
                    3 => format!("checkbox \"{text}\" state={state}"),
                    4 => format!("radio \"{text}\" state={state}"),
                    _ => format!("button \"{text}\""),
                },
                Kind::TextField if edit => format!("textfield \"{text}\""),
                Kind::TextField => format!("label \"{text}\""),
                Kind::Plain => "view".into(),
                _ => more::describe_view(v),
            };
            let mut flags = String::new();
            if !enabled {
                flags += " disabled";
            }
            if hidden {
                flags += " hidden";
            }
            out_line(&format!("{}{cls} {what} {}{flags}", "  ".repeat(depth + 1), fmt_rect(f)));
            for l in swiftui::dump(v, &"  ".repeat(depth + 2)) {
                out_line(&l);
            }
            for c in subs {
                walk(c, depth + 1);
            }
        }
        walk(content, 0);
        walk(wread(w, |d| d.toolbar_view), 0);
    }
    more::dump_status();
    let main = app(|a| a.main_menu);
    if main != 0 {
        fn walk_menu(m: Id, depth: usize) {
            if depth > 16 {
                return;
            }
            for i in mread(m, |x| x.items.clone()) {
                let (title, sep, sub, key, action) = iread(i, |d| (d.title.clone(), d.separator, d.submenu, d.key.clone(), d.action));
                if sep {
                    out_line(&format!("{}---", "  ".repeat(depth + 1)));
                    continue;
                }
                let mut line = format!("{}\"{title}\"", "  ".repeat(depth + 1));
                if !key.is_empty() {
                    line += &format!(" key={key}");
                }
                if action != 0 {
                    line += &format!(" action={}", sel_name(action));
                }
                out_line(&line);
                if sub != 0 {
                    walk_menu(sub, depth + 1);
                }
            }
        }
        out_line(&format!("menu (App: {})", app_name()));
        walk_menu(main, 0);
    }
}

// ---------------------------------------------------------------- NSApplicationMain & C functions

extern "sysv64" fn c_application_main(_argc: i32, _argv: usize) -> i32 {
    let principal = foundation::info_string("NSPrincipalClass").map(|n| host_class(&n)).filter(|&c| c != 0);
    let cls = principal.unwrap_or_else(|| host_class("NSApplication"));
    let me = send0(cls, sel!("sharedApplication"));
    if let Err(e) = more::load_main_interface() {
        fatal(&e);
    }
    if app_delegate() == 0 {
        // Code-only apps: instantiate the class adopting NSApplicationDelegate.
        let candidates: Vec<usize> = rt(|r| r.guest_classes.clone());
        let found = candidates.into_iter().find(|&c| class_conforms_name(c, "NSApplicationDelegate"));
        match found {
            Some(c) => {
                let d = send0(send0(c, sel!("alloc")), sel!("init"));
                send1(me, sel!("setDelegate:"), d);
                release(d);
            }
            None => {}
        }
    }
    send0(me, sel!("run"));
    0
}
extern "sysv64" fn c_beep() {
    // SAFETY: trivial Win32 call.
    unsafe { MessageBeep(0) };
}

pub fn function_symbol(name: &str) -> Option<usize> {
    Some(match name {
        "NSApplicationMain" => crate::macrt::arm::sig::note(file!(), stringify!(c_application_main), c_application_main as *const () as usize),
        "NSBeep" => crate::macrt::arm::sig::note(file!(), stringify!(c_beep), c_beep as *const () as usize),
        "NSRectFill" => crate::macrt::arm::sig::note(file!(), stringify!(rect_fill), rect_fill as *const () as usize),
        "NSRectFillUsingOperation" => crate::macrt::arm::sig::note(file!(), stringify!(rect_fill_op), rect_fill_op as *const () as usize),
        "NSFrameRect" => crate::macrt::arm::sig::note(file!(), stringify!(frame_rect), frame_rect as *const () as usize),
        "NSFrameRectWithWidth" => crate::macrt::arm::sig::note(file!(), stringify!(frame_rect_w), frame_rect_w as *const () as usize),
        "NSEraseRect" => crate::macrt::arm::sig::note(file!(), stringify!(rect_fill), rect_fill as *const () as usize),
        _ => return more::function_symbol(name).or_else(|| quartz::function_symbol(name)).or_else(|| extra::function_symbol(name)).or_else(|| swiftui::function_symbol(name)),
    })
}

// ---------------------------------------------------------------- class table

macro_rules! f {
    ($f:path as *const ()) => {
        crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)
    };
    ($e:expr) => {
        $e as usize
    };
}

pub fn defs() -> Vec<ClassDef> {
    vec![
        ClassDef::new("NSResponder", Some("NSObject"))
            .i("mouseDown:", f!(noop1 as *const ()))
            .i("mouseUp:", f!(noop1 as *const ()))
            .i("mouseDragged:", f!(noop1 as *const ()))
            .i("mouseMoved:", f!(noop1 as *const ()))
            .i("rightMouseDown:", f!(noop1 as *const ()))
            .i("keyDown:", f!(noop1 as *const ()))
            .i("keyUp:", f!(noop1 as *const ()))
            .i("acceptsFirstResponder", f!(ret_no as *const ()))
            .i("becomeFirstResponder", f!(ret_yes as *const ()))
            .i("resignFirstResponder", f!(ret_yes as *const ())),
        ClassDef::new("NSView", Some("NSResponder"))
            .i("initWithFrame:", f!(v_init_with_frame as *const ()))
            .i("init", f!(v_init as *const ()))
            .i("frame", f!(v_frame as *const ()))
            .i("bounds", f!(v_bounds as *const ()))
            .i("setFrame:", f!(v_set_frame as *const ()))
            .i("setFrameOrigin:", f!(v_set_origin as *const ()))
            .i("setFrameSize:", f!(v_set_size as *const ()))
            .i("addSubview:", f!(v_add_subview as *const ()))
            .i("addSubview:positioned:relativeTo:", f!(v_add_subview_pos as *const ()))
            .i("removeFromSuperview", f!(v_remove as *const ()))
            .i("subviews", f!(v_subviews as *const ()))
            .i("superview", f!(v_superview as *const ()))
            .i("window", f!(v_window as *const ()))
            .i("setHidden:", f!(v_set_hidden as *const ()))
            .i("setAlphaValue:", f!(v_set_alpha as *const ()))
            .i("alphaValue", f!(v_alpha as *const ()))
            .i("isHidden", f!(v_is_hidden as *const ()))
            .i("setAutoresizingMask:", f!(v_set_autoresizing as *const ()))
            .i("autoresizingMask", f!(v_autoresizing as *const ()))
            .i("setAutoresizesSubviews:", f!(v_set_autoresizes as *const ()))
            .i("isFlipped", f!(ret_no as *const ()))
            .i("setNeedsDisplay:", f!(v_set_needs_display as *const ()))
            .i("display", f!(v_display as *const ()))
            .i("setWantsLayer:", f!(noop1 as *const ()))
            .i("setTranslatesAutoresizingMaskIntoConstraints:", f!(noop1 as *const ()))
            .i("setToolTip:", f!(noop1 as *const ()))
            .i("tag", f!(v_tag as *const ()))
            .i("setTag:", f!(v_set_tag as *const ()))
            .i("viewWithTag:", f!(v_view_with_tag as *const ()))
            .i("convertPoint:fromView:", f!(v_convert_from as *const ()))
            .i("convertPoint:toView:", f!(v_convert_to as *const ()))
            .i("drawRect:", f!(noop_rect as *const ())),
        ClassDef::new("NSControl", Some("NSView"))
            .i("stringValue", f!(c_string_value as *const ()))
            .i("setStringValue:", f!(c_set_string_value as *const ()))
            .i("setObjectValue:", f!(c_set_object_value as *const ()))
            .i("intValue", f!(c_int_value as *const ()))
            .i("setIntValue:", f!(c_set_int_value as *const ()))
            .i("integerValue", f!(c_integer_value as *const ()))
            .i("setIntegerValue:", f!(c_set_integer_value as *const ()))
            .i("doubleValue", f!(c_double_value as *const ()))
            .i("setDoubleValue:", f!(c_set_double_value as *const ()))
            .i("floatValue", f!(c_float_value as *const ()))
            .i("setFloatValue:", f!(c_set_float_value as *const ()))
            .i("isEnabled", f!(c_is_enabled as *const ()))
            .i("setEnabled:", f!(c_set_enabled as *const ()))
            .i("font", f!(c_font as *const ()))
            .i("setFont:", f!(c_set_font as *const ()))
            .i("alignment", f!(c_alignment as *const ()))
            .i("setAlignment:", f!(c_set_alignment as *const ()))
            .i("target", f!(c_target as *const ()))
            .i("setTarget:", f!(c_set_target as *const ()))
            .i("action", f!(c_action as *const ()))
            .i("setAction:", f!(c_set_action as *const ()))
            .i("sizeToFit", f!(c_size_to_fit as *const ()))
            .i("performClick:", f!(c_perform_click as *const ()))
            .i("sendAction:to:", f!(c_send_action as *const ()))
            .i("setContinuous:", f!(noop1 as *const ()))
            .i("acceptsFirstResponder", f!(ret_yes as *const ())),
        ClassDef::new("NSButton", Some("NSControl"))
            .c("buttonWithTitle:target:action:", f!(b_cls_with_title as *const ()))
            .c("checkboxWithTitle:target:action:", f!(b_cls_checkbox as *const ()))
            .c("radioButtonWithTitle:target:action:", f!(b_cls_radio as *const ()))
            .i("title", f!(c_string_value as *const ()))
            .i("setTitle:", f!(c_set_string_value as *const ()))
            .i("setButtonType:", f!(b_set_button_type as *const ()))
            .i("setBezelStyle:", f!(b_set_bezel as *const ()))
            .i("bezelStyle", f!(b_bezel as *const ()))
            .i("setBordered:", f!(b_set_bordered as *const ()))
            .i("state", f!(b_state as *const ()))
            .i("setState:", f!(b_set_state as *const ()))
            .i("keyEquivalent", f!(b_key_equiv as *const ()))
            .i("setKeyEquivalent:", f!(b_set_key_equiv as *const ()))
            .i("setImage:", f!(noop1 as *const ()))
            .i("setKeyEquivalentModifierMask:", f!(noop1 as *const ())),
        ClassDef::new("NSTextField", Some("NSControl"))
            .c("labelWithString:", f!(t_cls_label as *const ()))
            .c("wrappingLabelWithString:", f!(t_cls_label as *const ()))
            .c("textFieldWithString:", f!(t_cls_text_field as *const ()))
            .i("setEditable:", f!(t_set_editable as *const ()))
            .i("isEditable", f!(t_is_editable as *const ()))
            .i("setSelectable:", f!(t_set_selectable as *const ()))
            .i("setBezeled:", f!(t_set_bezeled as *const ()))
            .i("isBezeled", f!(t_is_bezeled as *const ()))
            .i("setBordered:", f!(t_set_bordered as *const ()))
            .i("setDrawsBackground:", f!(t_set_draws_bg as *const ()))
            .i("setBackgroundColor:", f!(noop1 as *const ()))
            .i("setTextColor:", f!(t_set_text_color as *const ()))
            .i("textColor", f!(t_text_color as *const ()))
            .i("setPlaceholderString:", f!(t_set_placeholder as *const ()))
            .i("placeholderString", f!(t_placeholder as *const ()))
            .i("setDelegate:", f!(t_set_delegate as *const ()))
            .i("delegate", f!(t_delegate as *const ()))
            .i("setLineBreakMode:", f!(noop1 as *const ()))
            .i("setUsesSingleLineMode:", f!(noop1 as *const ()))
            .i("setMaximumNumberOfLines:", f!(noop1 as *const ()))
            .i("setPreferredMaxLayoutWidth:", f!(noop_f64 as *const ()))
            .i("setBezelStyle:", f!(noop1 as *const ())),
        ClassDef::new("NSSecureTextField", Some("NSTextField")),
        ClassDef::new("NSWindow", Some("NSResponder"))
            .i("initWithContentRect:styleMask:backing:defer:", f!(w_init_content as *const ()))
            .i("init", f!(w_init as *const ()))
            .i("title", f!(w_title as *const ()))
            .i("setTitle:", f!(w_set_title as *const ()))
            .i("contentView", f!(w_content_view as *const ()))
            .i("setContentView:", f!(w_set_content_view as *const ()))
            .i("makeKeyAndOrderFront:", f!(w_make_key_front as *const ()))
            .i("orderFront:", f!(w_order_front as *const ()))
            .i("orderFrontRegardless", f!(w_order_front_regardless as *const ()))
            .i("makeKeyWindow", f!(w_make_key as *const ()))
            .i("makeMainWindow", f!(w_make_key as *const ()))
            .i("orderOut:", f!(w_order_out as *const ()))
            .i("setIsVisible:", f!(w_set_is_visible as *const ()))
            .i("isVisible", f!(w_is_visible as *const ()))
            .i("isKeyWindow", f!(w_is_key as *const ()))
            .i("center", f!(w_center as *const ()))
            .i("close", f!(w_close as *const ()))
            .i("performClose:", f!(w_perform_close as *const ()))
            .i("miniaturize:", f!(w_miniaturize as *const ()))
            .i("performMiniaturize:", f!(w_miniaturize as *const ()))
            .i("zoom:", f!(w_zoom as *const ()))
            .i("performZoom:", f!(w_zoom as *const ()))
            .i("toggleFullScreen:", f!(w_toggle_full as *const ()))
            .i("setDelegate:", f!(w_set_delegate as *const ()))
            .i("delegate", f!(w_delegate as *const ()))
            .i("frame", f!(w_frame as *const ()))
            .i("contentLayoutRect", f!(w_content_rect as *const ()))
            .i("setFrame:display:", f!(w_set_frame_display as *const ()))
            .i("setFrame:display:animate:", f!(w_set_frame_display_animate as *const ()))
            .i("setFrameOrigin:", f!(w_set_frame_origin as *const ()))
            .i("setFrameTopLeftPoint:", f!(w_set_frame_origin as *const ()))
            .i("setContentSize:", f!(w_set_content_size as *const ()))
            .i("setMinSize:", f!(w_set_min_size as *const ()))
            .i("setContentMinSize:", f!(w_set_min_size as *const ()))
            .i("setMaxSize:", f!(noop_size as *const ()))
            .i("setContentMaxSize:", f!(noop_size as *const ()))
            .i("styleMask", f!(w_style_mask as *const ()))
            .i("setBackgroundColor:", f!(w_set_bg as *const ()))
            .i("makeFirstResponder:", f!(w_make_first_responder as *const ()))
            .i("firstResponder", f!(w_first_responder as *const ()))
            .i("setInitialFirstResponder:", f!(noop1 as *const ()))
            .i("windowController", f!(w_controller as *const ()))
            .i("setWindowController:", f!(w_set_controller as *const ()))
            .i("setReleasedWhenClosed:", f!(noop1 as *const ()))
            .i("setFrameAutosaveName:", f!(w_set_autosave as *const ()))
            .i("setTitleVisibility:", f!(noop1 as *const ()))
            .i("setTitlebarAppearsTransparent:", f!(noop1 as *const ()))
            .i("setLevel:", f!(noop1 as *const ()))
            .i("setCollectionBehavior:", f!(noop1 as *const ()))
            .i("setRestorable:", f!(noop1 as *const ()))
            .i("setOpaque:", f!(noop1 as *const ()))
            .i("setHasShadow:", f!(noop1 as *const ()))
            .i("setMovableByWindowBackground:", f!(noop1 as *const ()))
            .i("setTabbingMode:", f!(noop1 as *const ()))
            .i("setAppearance:", f!(noop1 as *const ()))
            .i("setStyleMask:", f!(w_set_style_mask as *const ()))
            .i("setAcceptsMouseMovedEvents:", f!(noop1 as *const ()))
            .i("display", f!(noop0 as *const ()))
            .i("update", f!(noop0 as *const ())),
        ClassDef::new("NSPanel", Some("NSWindow")),
        ClassDef::new("NSWindowController", Some("NSResponder"))
            .i("initWithWindow:", f!(wc_init_window as *const ()))
            .i("window", f!(wc_window as *const ()))
            .i("setWindow:", f!(wc_set_window as *const ()))
            .i("showWindow:", f!(wc_show as *const ()))
            .i("close", f!(wc_close as *const ()))
            .i("windowDidLoad", f!(noop0 as *const ())),
        ClassDef::new("NSApplication", Some("NSResponder"))
            .c("sharedApplication", f!(a_shared as *const ()))
            .i("setActivationPolicy:", f!(a_set_policy as *const ()))
            .i("activationPolicy", f!(a_policy as *const ()))
            .i("setDelegate:", f!(a_set_delegate as *const ()))
            .i("delegate", f!(a_delegate as *const ()))
            .i("run", f!(a_run as *const ()))
            .i("finishLaunching", f!(a_finish_launching as *const ()))
            .i("stop:", f!(a_stop as *const ()))
            .i("terminate:", f!(a_terminate as *const ()))
            .i("activateIgnoringOtherApps:", f!(noop1 as *const ()))
            .i("activate", f!(noop0 as *const ()))
            .i("isActive", f!(ret_yes as *const ()))
            .i("setMainMenu:", f!(a_set_main_menu as *const ()))
            .i("mainMenu", f!(a_main_menu as *const ()))
            .i("setServicesMenu:", f!(noop1 as *const ()))
            .i("setWindowsMenu:", f!(noop1 as *const ()))
            .i("setHelpMenu:", f!(noop1 as *const ()))
            .i("setAppleMenu:", f!(noop1 as *const ()))
            .i("windows", f!(a_windows as *const ()))
            .i("keyWindow", f!(a_key_window as *const ()))
            .i("mainWindow", f!(a_key_window as *const ()))
            .i("sendAction:to:from:", f!(a_send_action as *const ()))
            .i("hide:", f!(a_hide as *const ()))
            .i("unhide:", f!(noop1 as *const ()))
            .i("hideOtherApplications:", f!(noop1 as *const ()))
            .i("unhideAllApplications:", f!(noop1 as *const ()))
            .i("orderFrontStandardAboutPanel:", f!(a_about as *const ()))
            .i("arrangeInFront:", f!(noop1 as *const ()))
            .i("isRunning", f!(a_is_running as *const ()))
            .i("setApplicationIconImage:", f!(noop1 as *const ()))
            .i("requestUserAttention:", f!(ret_nil_arg as *const ()))
            .i("runModalForWindow:", f!(a_run_modal as *const ()))
            .i("stopModal", f!(a_stop_modal as *const ()))
            .i("stopModalWithCode:", f!(a_stop_modal_code as *const ()))
            .i("abortModal", f!(a_stop_modal as *const ()))
            .i("updateWindows", f!(noop0 as *const ()))
            .i("setAppearance:", f!(noop1 as *const ())),
        ClassDef::new("NSMenu", Some("NSObject"))
            .i("initWithTitle:", f!(mn_init_title as *const ()))
            .i("init", f!(mn_init as *const ()))
            .i("addItem:", f!(mn_add_item as *const ()))
            .i("insertItem:atIndex:", f!(mn_insert_item as *const ()))
            .i("addItemWithTitle:action:keyEquivalent:", f!(mn_add_with_title as *const ()))
            .i("removeItem:", f!(mn_remove_item as *const ()))
            .i("removeItemAtIndex:", f!(mn_remove_at as *const ()))
            .i("removeAllItems", f!(mn_remove_all as *const ()))
            .i("itemArray", f!(mn_items as *const ()))
            .i("numberOfItems", f!(mn_count as *const ()))
            .i("itemAtIndex:", f!(mn_item_at as *const ()))
            .i("itemWithTitle:", f!(mn_item_with_title as *const ()))
            .i("itemWithTag:", f!(mn_item_with_tag as *const ()))
            .i("title", f!(mn_title as *const ()))
            .i("setTitle:", f!(mn_set_title as *const ()))
            .i("setAutoenablesItems:", f!(noop1 as *const ()))
            .i("setSubmenu:forItem:", f!(mn_set_submenu_for as *const ())),
        ClassDef::new("NSMenuItem", Some("NSObject"))
            .c("separatorItem", f!(mi_cls_separator as *const ()))
            .i("initWithTitle:action:keyEquivalent:", f!(mi_init_title as *const ()))
            .i("init", f!(mi_init as *const ()))
            .i("title", f!(mi_title as *const ()))
            .i("setTitle:", f!(mi_set_title as *const ()))
            .i("action", f!(mi_action as *const ()))
            .i("setAction:", f!(mi_set_action as *const ()))
            .i("target", f!(mi_target as *const ()))
            .i("setTarget:", f!(mi_set_target as *const ()))
            .i("keyEquivalent", f!(mi_key as *const ()))
            .i("setKeyEquivalent:", f!(mi_set_key as *const ()))
            .i("setKeyEquivalentModifierMask:", f!(mi_set_mods as *const ()))
            .i("submenu", f!(mi_submenu as *const ()))
            .i("setSubmenu:", f!(mi_set_submenu as *const ()))
            .i("hasSubmenu", f!(mi_has_submenu as *const ()))
            .i("tag", f!(mi_tag as *const ()))
            .i("setTag:", f!(mi_set_tag as *const ()))
            .i("isEnabled", f!(mi_enabled as *const ()))
            .i("setEnabled:", f!(mi_set_enabled as *const ()))
            .i("state", f!(mi_state as *const ()))
            .i("setState:", f!(mi_set_state as *const ()))
            .i("representedObject", f!(mi_represented as *const ()))
            .i("setRepresentedObject:", f!(mi_set_represented as *const ()))
            .i("isSeparatorItem", f!(mi_is_separator as *const ()))
            .i("setHidden:", f!(mi_set_hidden as *const ()))
            .i("setImage:", f!(noop1 as *const ()))
            .i("setToolTip:", f!(noop1 as *const ())),
        ClassDef::new("NSFont", Some("NSObject"))
            .c("systemFontOfSize:", f!(f_system as *const ()))
            .c("labelFontOfSize:", f!(f_system as *const ()))
            .c("messageFontOfSize:", f!(f_system as *const ()))
            .c("boldSystemFontOfSize:", f!(f_bold as *const ()))
            .c("systemFontOfSize:weight:", f!(f_system_weight as *const ()))
            .c("monospacedSystemFontOfSize:weight:", f!(f_mono_weight as *const ()))
            .c("monospacedDigitSystemFontOfSize:weight:", f!(f_digits as *const ()))
            .c("userFixedPitchFontOfSize:", f!(f_mono as *const ()))
            .c("fontWithName:size:", f!(f_named as *const ()))
            .c("systemFontSize", f!(f_system_size as *const ()))
            .c("smallSystemFontSize", f!(f_small_size as *const ()))
            .c("labelFontSize", f!(f_system_size as *const ()))
            .i("pointSize", f!(f_point_size as *const ()))
            .i("fontName", f!(f_name as *const ()))
            .i("familyName", f!(f_name as *const ())),
        ClassDef::new("NSColor", Some("NSObject"))
            .c("colorWithRed:green:blue:alpha:", f!(col_rgba as *const ()))
            .c("colorWithCalibratedRed:green:blue:alpha:", f!(col_rgba as *const ()))
            .c("colorWithDeviceRed:green:blue:alpha:", f!(col_rgba as *const ()))
            .c("colorWithSRGBRed:green:blue:alpha:", f!(col_rgba as *const ()))
            .c("colorWithWhite:alpha:", f!(col_white as *const ()))
            .c("colorWithCalibratedWhite:alpha:", f!(col_white as *const ()))
            .c("colorWithHue:saturation:brightness:alpha:", f!(col_hsba as *const ()))
            .c("colorWithCalibratedHue:saturation:brightness:alpha:", f!(col_hsba as *const ()))
            .c("blackColor", f!(col_black as *const ()))
            .c("whiteColor", f!(col_white0 as *const ()))
            .c("redColor", f!(col_red as *const ()))
            .c("greenColor", f!(col_green as *const ()))
            .c("blueColor", f!(col_blue as *const ()))
            .c("grayColor", f!(col_gray as *const ()))
            .c("lightGrayColor", f!(col_light_gray as *const ()))
            .c("darkGrayColor", f!(col_dark_gray as *const ()))
            .c("yellowColor", f!(col_yellow as *const ()))
            .c("orangeColor", f!(col_orange as *const ()))
            .c("purpleColor", f!(col_purple as *const ()))
            .c("brownColor", f!(col_brown as *const ()))
            .c("cyanColor", f!(col_cyan as *const ()))
            .c("magentaColor", f!(col_magenta as *const ()))
            .c("clearColor", f!(col_clear as *const ()))
            .c("systemRedColor", f!(col_sys_red as *const ()))
            .c("systemGreenColor", f!(col_sys_green as *const ()))
            .c("systemBlueColor", f!(col_sys_blue as *const ()))
            .c("systemOrangeColor", f!(col_sys_orange as *const ()))
            .c("controlAccentColor", f!(col_sys_blue as *const ()))
            .c("linkColor", f!(col_sys_blue as *const ()))
            .c("windowBackgroundColor", f!(col_window_bg as *const ()))
            .c("controlColor", f!(col_window_bg as *const ()))
            .c("underPageBackgroundColor", f!(col_window_bg as *const ()))
            .c("controlBackgroundColor", f!(col_control_bg as *const ()))
            .c("textBackgroundColor", f!(col_control_bg as *const ()))
            .c("textColor", f!(col_black as *const ()))
            .c("controlTextColor", f!(col_black as *const ()))
            .c("labelColor", f!(col_label as *const ()))
            .c("secondaryLabelColor", f!(col_secondary as *const ()))
            .c("tertiaryLabelColor", f!(col_secondary as *const ()))
            .c("disabledControlTextColor", f!(col_secondary as *const ()))
            .c("separatorColor", f!(col_separator as *const ()))
            .c("gridColor", f!(col_light_gray as *const ()))
            .c("selectedTextBackgroundColor", f!(col_selection as *const ()))
            .c("selectedContentBackgroundColor", f!(col_selection as *const ()))
            .i("set", f!(col_set as *const ()))
            .i("setFill", f!(col_set_fill as *const ()))
            .i("setStroke", f!(col_set_stroke as *const ()))
            .i("redComponent", f!(col_r as *const ()))
            .i("greenComponent", f!(col_g as *const ()))
            .i("blueComponent", f!(col_b as *const ()))
            .i("alphaComponent", f!(col_a as *const ()))
            .i("colorWithAlphaComponent:", f!(col_with_alpha as *const ()))
            .i("CGColor", f!(obj_self_v as *const ()))
            .i("colorUsingColorSpace:", f!(ret_self1 as *const ()))
            .i("copyWithZone:", f!(retain_self1 as *const ())),
        ClassDef::new("NSScreen", Some("NSObject"))
            .c("mainScreen", f!(sc_main as *const ()))
            .c("screens", f!(sc_screens as *const ()))
            .i("frame", f!(sc_frame as *const ()))
            .i("visibleFrame", f!(sc_visible as *const ()))
            .i("backingScaleFactor", f!(sc_scale as *const ())),
        ClassDef::new("NSAlert", Some("NSObject"))
            .i("init", f!(al_init as *const ()))
            .i("setMessageText:", f!(al_set_message as *const ()))
            .i("messageText", f!(al_message as *const ()))
            .i("setInformativeText:", f!(al_set_info as *const ()))
            .i("informativeText", f!(al_info as *const ()))
            .i("setAlertStyle:", f!(al_set_style as *const ()))
            .i("addButtonWithTitle:", f!(al_add_button as *const ()))
            .i("buttons", f!(al_buttons as *const ()))
            .i("runModal", f!(al_run_modal as *const ()))
            .i("beginSheetModalForWindow:completionHandler:", f!(al_begin_sheet as *const ()))
            .i("setIcon:", f!(noop1 as *const ()))
            .i("setShowsHelp:", f!(noop1 as *const ())),
        ClassDef::new("NSEvent", Some("NSObject"))
            .i("locationInWindow", f!(ev_location as *const ()))
            .i("type", f!(ev_type as *const ()))
            .i("clickCount", f!(ev_clicks as *const ()))
            .i("modifierFlags", f!(ev_mods as *const ()))
            .i("window", f!(ev_window as *const ())),
        ClassDef::new("NSBezierPath", Some("NSObject"))
            .c("bezierPath", f!(bp_cls_path as *const ()))
            .c("bezierPathWithRect:", f!(bp_cls_rect as *const ()))
            .c("bezierPathWithOvalInRect:", f!(bp_cls_oval as *const ()))
            .c("bezierPathWithRoundedRect:xRadius:yRadius:", f!(bp_cls_round as *const ()))
            .c("fillRect:", f!(bp_cls_fill_rect as *const ()))
            .c("strokeRect:", f!(bp_cls_stroke_rect as *const ()))
            .c("strokeLineFromPoint:toPoint:", f!(bp_cls_stroke_line as *const ()))
            .i("moveToPoint:", f!(bp_move as *const ()))
            .i("lineToPoint:", f!(bp_line as *const ()))
            .i("closePath", f!(bp_close as *const ()))
            .i("appendBezierPathWithRect:", f!(bp_append_rect as *const ()))
            .i("appendBezierPathWithOvalInRect:", f!(bp_append_oval as *const ()))
            .i("fill", f!(bp_fill as *const ()))
            .i("stroke", f!(bp_stroke as *const ()))
            .i("setLineWidth:", f!(bp_set_width as *const ()))
            .i("lineWidth", f!(bp_width as *const ())),
        ClassDef::new("NSGraphicsContext", Some("NSObject")).c("currentContext", f!(ret_nil as *const ())),
        ClassDef::new("NSTimer", Some("NSObject"))
            .c("scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:", f!(tm_scheduled as *const ()))
            .c("timerWithTimeInterval:target:selector:userInfo:repeats:", f!(tm_timer as *const ()))
            .i("invalidate", f!(tm_invalidate as *const ()))
            .i("isValid", f!(tm_is_valid as *const ()))
            .i("fire", f!(tm_fire as *const ()))
            .i("userInfo", f!(tm_user_info as *const ()))
            .i("timeInterval", f!(tm_interval as *const ())),
        ClassDef::new("NSRunLoop", Some("NSObject"))
            .c("currentRunLoop", f!(rl_current as *const ()))
            .c("mainRunLoop", f!(rl_current as *const ()))
            .c("addTimer:forMode:", f!(rl_add_timer as *const ()))
            .i("addTimer:forMode:", f!(rl_add_timer as *const ())),
        ClassDef::new("NSUserDefaults", Some("NSMutableDictionary"))
            .c("standardUserDefaults", f!(ud_standard as *const ()))
            .i("integerForKey:", f!(ud_integer as *const ()))
            .i("boolForKey:", f!(ud_bool as *const ()))
            .i("doubleForKey:", f!(ud_double as *const ()))
            .i("stringForKey:", f!(ud_string as *const ()))
            .i("arrayForKey:", f!(ud_array as *const ()))
            .i("stringArrayForKey:", f!(ud_array as *const ()))
            .i("dictionaryForKey:", f!(ud_dict as *const ()))
            .i("dataForKey:", f!(ud_data as *const ()))
            .i("setInteger:forKey:", f!(ud_set_integer as *const ()))
            .i("setBool:forKey:", f!(ud_set_bool as *const ()))
            .i("setDouble:forKey:", f!(ud_set_double as *const ()))
            .i("setObject:forKey:", f!(more::ud_set as *const ()))
            .i("objectForKey:", f!(more::ud_object as *const ()))
            .i("valueForKey:", f!(more::ud_object as *const ()))
            .i("removeObjectForKey:", f!(more::ud_remove as *const ()))
            .i("registerDefaults:", f!(ud_register as *const ()))
            .i("synchronize", f!(ret_yes as *const ())),
    ]
}

extern "sysv64" fn noop_rect(_o: Id, _s: Sel, _r: Rect) {}
extern "sysv64" fn noop_f64(_o: Id, _s: Sel, _v: f64) {}
extern "sysv64" fn noop_size(_o: Id, _s: Sel, _v: Size) {}
extern "sysv64" fn ret_nil_arg(_o: Id, _s: Sel, _a: usize) -> Id {
    0
}
extern "sysv64" fn obj_self_v(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn retain_self1(o: Id, _s: Sel, _z: usize) -> Id {
    retain(o)
}

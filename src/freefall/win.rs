//! Win32 host for the Freefall windows: per-pixel-alpha layered windows
//! (anti-aliased rounded corners and soft shadows), one message loop, a hidden
//! owner window for the tray icon, timers, hotkeys and cross-thread wakeups.

use super::gfx::{Canvas, R};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_WAKE: u32 = WM_APP + 1;
pub const WM_TRAY: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hw(pub isize);

impl Hw {
    pub fn h(self) -> HWND {
        self.0 as HWND
    }
}

#[derive(Debug, Clone)]
pub enum Ev {
    Move(Hw, f32, f32),
    Down(Hw, f32, f32, bool),
    Up(Hw, f32, f32, bool),
    Wheel(Hw, f32),
    Leave(Hw),
    Char(Hw, char),
    Key(Hw, u32, bool),
    Activate(Hw, bool),
    Close(Hw),
    Timer(usize),
    Tray(u32),
    Hotkey(i32),
    Wake,
    /// Another launch asked this instance to show itself.
    Reopen,
    Dpi,
}

/// Per-window data the window procedure needs synchronously.
#[derive(Default, Clone)]
pub struct Meta {
    /// Device pixels per point.
    pub scale: f32,
    /// Offset of the content inside the bitmap (shadow margin), points.
    pub margin: f32,
    /// Areas that move the window when dragged (content points).
    pub drag: Vec<R>,
    /// Areas inside `drag` that stay clickable (buttons).
    pub no_drag: Vec<R>,
    /// Areas that show the text cursor.
    pub ibeam: Vec<R>,
    /// The window's content rect (content points); outside is click-through shadow.
    pub content: R,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static HANDLER: RefCell<Option<Box<dyn FnMut(Ev) -> bool>>> = const { RefCell::new(None) };
    static META: RefCell<HashMap<isize, Meta>> = RefCell::new(HashMap::new());
    static TRACKING: RefCell<std::collections::HashSet<isize>> = RefCell::new(Default::default());
}

static OWNER: AtomicIsize = AtomicIsize::new(0);

/// The hidden owner window (tray callbacks, timers, wakeups).
pub fn owner() -> Hw {
    Hw(OWNER.load(Ordering::Relaxed))
}

/// Wakes the UI thread from any thread.
pub fn wake() {
    let h = OWNER.load(Ordering::Relaxed);
    if h != 0 {
        // SAFETY: posting to a window handle owned by this process.
        unsafe { PostMessageW(h as HWND, WM_WAKE, 0, 0) };
    }
}

pub fn set_meta(hw: Hw, m: Meta) {
    META.with(|t| t.borrow_mut().insert(hw.0, m));
}

pub fn meta(hw: Hw) -> Meta {
    META.with(|t| t.borrow().get(&hw.0).cloned().unwrap_or_default())
}

fn push(ev: Ev) {
    QUEUE.with(|q| q.borrow_mut().push_back(ev));
    drain();
}

/// Runs queued events through the handler unless it is already running
/// (a modal loop inside the handler re-enters the window procedure).
pub fn drain() {
    loop {
        let Some(ev) = QUEUE.with(|q| q.borrow_mut().pop_front()) else { return };
        let ran = HANDLER.with(|h| match h.try_borrow_mut() {
            Ok(mut b) => match b.as_mut() {
                Some(f) => f(ev.clone()),
                None => true,
            },
            Err(_) => false,
        });
        if !ran {
            QUEUE.with(|q| q.borrow_mut().push_front(ev));
            return;
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const CLASS: &str = "MachdockFreefallWindow";

fn lp_xy(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32)
}

fn to_pt(hw: Hw, lp: LPARAM) -> (f32, f32) {
    let (x, y) = lp_xy(lp);
    let m = meta(hw);
    let s = if m.scale > 0.0 { m.scale } else { 1.0 };
    (x as f32 / s - m.margin, y as f32 / s - m.margin)
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hw = Hw(h as isize);
    match msg {
        WM_WAKE => {
            push(if wp == 1 { Ev::Reopen } else { Ev::Wake });
            return 0;
        }
        WM_TRAY => {
            push(Ev::Tray((lp & 0xFFFF) as u32));
            return 0;
        }
        WM_TIMER => {
            push(Ev::Timer(wp));
            return 0;
        }
        WM_HOTKEY => {
            push(Ev::Hotkey(wp as i32));
            return 0;
        }
        WM_NCHITTEST => {
            let (sx, sy) = lp_xy(lp);
            let mut p = POINT { x: sx, y: sy };
            // SAFETY: valid handle.
            unsafe { ScreenToClient(h, &mut p) };
            let m = meta(hw);
            let s = if m.scale > 0.0 { m.scale } else { 1.0 };
            let (x, y) = (p.x as f32 / s - m.margin, p.y as f32 / s - m.margin);
            if m.content.w > 0.0 && !m.content.contains(x, y) {
                return HTTRANSPARENT as LRESULT;
            }
            if m.drag.iter().any(|r| r.contains(x, y)) && !m.no_drag.iter().any(|r| r.contains(x, y)) {
                return HTCAPTION as LRESULT;
            }
            return HTCLIENT as LRESULT;
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) as u32 == HTCLIENT {
                let mut p = POINT { x: 0, y: 0 };
                // SAFETY: plain cursor queries.
                unsafe {
                    GetCursorPos(&mut p);
                    ScreenToClient(h, &mut p);
                }
                let m = meta(hw);
                let s = if m.scale > 0.0 { m.scale } else { 1.0 };
                let (x, y) = (p.x as f32 / s - m.margin, p.y as f32 / s - m.margin);
                let id = if m.ibeam.iter().any(|r| r.contains(x, y)) { IDC_IBEAM } else { IDC_ARROW };
                // SAFETY: system cursor.
                unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), id)) };
                return 1;
            }
        }
        WM_MOUSEMOVE => {
            let fresh = TRACKING.with(|t| t.borrow_mut().insert(hw.0));
            if fresh {
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                // SAFETY: valid struct.
                unsafe { TrackMouseEvent(&mut tme) };
            }
            let (x, y) = to_pt(hw, lp);
            push(Ev::Move(hw, x, y));
            return 0;
        }
        WM_MOUSELEAVE => {
            TRACKING.with(|t| t.borrow_mut().remove(&hw.0));
            push(Ev::Leave(hw));
            return 0;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: valid handle.
            unsafe { SetCapture(h) };
            let (x, y) = to_pt(hw, lp);
            push(Ev::Down(hw, x, y, msg == WM_RBUTTONDOWN));
            return 0;
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: releasing our own capture.
            unsafe { ReleaseCapture() };
            let (x, y) = to_pt(hw, lp);
            push(Ev::Up(hw, x, y, msg == WM_RBUTTONUP));
            return 0;
        }
        WM_MOUSEWHEEL => {
            let d = ((wp >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            push(Ev::Wheel(hw, d));
            return 0;
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp as u32) {
                push(Ev::Char(hw, c));
            }
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            push(Ev::Key(hw, wp as u32, true));
            if msg == WM_SYSKEYDOWN && wp as u32 != 0x73 {
                return 0;
            }
        }
        WM_KEYUP => {
            push(Ev::Key(hw, wp as u32, false));
            return 0;
        }
        WM_ACTIVATE => {
            push(Ev::Activate(hw, (wp & 0xFFFF) as u32 != WA_INACTIVE));
        }
        WM_CLOSE => {
            push(Ev::Close(hw));
            return 0;
        }
        WM_DPICHANGED => {
            push(Ev::Dpi);
            return 0;
        }
        WM_MOUSEACTIVATE => {
            // SAFETY: reading our own style.
            let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
            if ex & WS_EX_NOACTIVATE != 0 {
                return MA_NOACTIVATE as LRESULT;
            }
        }
        _ => {}
    }
    // SAFETY: default processing.
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Registers the class, makes the process per-monitor DPI aware and creates
/// the hidden owner window. Call once on the UI thread.
/// The handler returns false when it is busy (the event is kept for later).
pub fn init(owner_title: &str, handler: Box<dyn FnMut(Ev) -> bool>) -> Hw {
    // SAFETY: plain Win32 setup on the UI thread.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(std::ptr::null());
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: LoadIconW(inst, 1 as _),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);
        let title = wide(owner_title);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        OWNER.store(h as isize, Ordering::Relaxed);
        HANDLER.with(|c| *c.borrow_mut() = Some(handler));
        Hw(h as isize)
    }
}

/// Asks a running instance (found by its owner window title) to show itself.
pub fn signal_running(owner_title: &str) -> bool {
    let cls = wide(CLASS);
    let t = wide(owner_title);
    // SAFETY: window lookup and a posted message.
    unsafe {
        let h = FindWindowW(cls.as_ptr(), t.as_ptr());
        if h.is_null() {
            return false;
        }
        PostMessageW(h, WM_WAKE, 1, 0);
        true
    }
}

pub fn run_loop() {
    // SAFETY: standard message loop.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        drain();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            drain();
        }
    }
}

pub fn quit() {
    // SAFETY: ends the loop on this thread.
    unsafe { PostQuitMessage(0) };
}

#[derive(Clone, Copy)]
pub enum Kind {
    /// A titled app window (taskbar button, activates).
    App,
    /// A borderless popover (no taskbar button, topmost).
    Popover,
    /// Click-through topmost overlay that never activates.
    Overlay,
}

pub fn create(kind: Kind, title: &str, x: i32, y: i32, w: i32, h: i32) -> Hw {
    let ex = match kind {
        Kind::App => WS_EX_LAYERED | WS_EX_APPWINDOW,
        Kind::Popover => WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        Kind::Overlay => WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
    };
    let style = match kind {
        Kind::App => WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
        _ => WS_POPUP,
    };
    let cls = wide(CLASS);
    let t = wide(title);
    // SAFETY: creating a window of our registered class.
    let h = unsafe {
        CreateWindowExW(ex, cls.as_ptr(), t.as_ptr(), style, x, y, w.max(1), h.max(1), std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null())
    };
    Hw(h as isize)
}

pub fn destroy(hw: Hw) {
    META.with(|t| t.borrow_mut().remove(&hw.0));
    // SAFETY: our own window.
    unsafe { DestroyWindow(hw.h()) };
}

pub fn dpi_scale(hw: Hw) -> f32 {
    // SAFETY: valid handle.
    let d = unsafe { GetDpiForWindow(hw.h()) };
    if d == 0 { 1.0 } else { d as f32 / 96.0 }
}

/// Scale of the monitor at a screen point.
pub fn scale_at(x: i32, y: i32) -> f32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    // SAFETY: monitor queries.
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) != 0 {
            return 1.0;
        }
        dx as f32 / 96.0
    }
}

/// Work area (physical pixels) of the monitor at a point.
pub fn work_area_at(x: i32, y: i32) -> RECT {
    // SAFETY: monitor queries.
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcWork
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: out-pointer.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn window_rect(hw: Hw) -> RECT {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: valid handle.
    unsafe { GetWindowRect(hw.h(), &mut r) };
    r
}

pub fn is_visible(hw: Hw) -> bool {
    // SAFETY: valid handle.
    unsafe { IsWindowVisible(hw.h()) != 0 }
}

pub fn show(hw: Hw, activate: bool) {
    // SAFETY: valid handle.
    unsafe {
        ShowWindow(hw.h(), if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
    }
    if activate {
        force_foreground(hw);
    }
}

/// Brings our window to the front even when another app owns the foreground
/// (tray clicks and hotkeys arrive while the previous app is still active).
/// Plain SetForegroundWindow is refused then and the popover never gets focus.
pub fn force_foreground(hw: Hw) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    // SAFETY: valid handles; the input queues are detached again right away.
    unsafe {
        let fg = GetForegroundWindow();
        if fg == hw.h() {
            return;
        }
        let me = GetCurrentThreadId();
        let other = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let attached = other != 0 && other != me && AttachThreadInput(me, other, 1) != 0;
        BringWindowToTop(hw.h());
        SetForegroundWindow(hw.h());
        SetFocus(hw.h());
        if attached {
            AttachThreadInput(me, other, 0);
        }
    }
}

pub fn hide(hw: Hw) {
    // SAFETY: valid handle.
    unsafe { ShowWindow(hw.h(), SW_HIDE) };
}

pub fn minimize(hw: Hw) {
    // SAFETY: valid handle.
    unsafe { ShowWindow(hw.h(), SW_MINIMIZE) };
}

pub fn is_minimized(hw: Hw) -> bool {
    // SAFETY: valid handle.
    unsafe { IsIconic(hw.h()) != 0 }
}

pub fn restore(hw: Hw) {
    // SAFETY: valid handle.
    unsafe {
        ShowWindow(hw.h(), SW_RESTORE);
        SetForegroundWindow(hw.h());
    }
}

pub fn set_click_through(hw: Hw, through: bool) {
    // SAFETY: toggling an extended style bit on our own window.
    unsafe {
        let ex = GetWindowLongPtrW(hw.h(), GWL_EXSTYLE) as u32;
        let new = if through { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT };
        if new != ex {
            SetWindowLongPtrW(hw.h(), GWL_EXSTYLE, new as isize);
        }
    }
}

/// Keeps a window out of screenshots and screen recordings (the original's
/// `sharingType = .none` on its overlay).
pub fn exclude_from_capture(hw: Hw, exclude: bool) {
    // SAFETY: valid handle.
    unsafe { SetWindowDisplayAffinity(hw.h(), if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
}

pub fn set_timer(id: usize, ms: u32) {
    // SAFETY: timer on our owner window.
    unsafe { SetTimer(owner().h(), id, ms, None) };
}

pub fn kill_timer(id: usize) {
    // SAFETY: timer on our owner window.
    unsafe { KillTimer(owner().h(), id) };
}

pub fn set_icon(hw: Hw, big: HICON, small: HICON) {
    // SAFETY: valid handles.
    unsafe {
        SendMessageW(hw.h(), WM_SETICON, ICON_BIG as usize, big as isize);
        SendMessageW(hw.h(), WM_SETICON, ICON_SMALL as usize, small as isize);
    }
}

/// Pushes a canvas to a layered window at screen position (x, y) in pixels.
pub fn present(hw: Hw, c: &Canvas, x: i32, y: i32) {
    let w = c.pm.width() as i32;
    let h = c.pm.height() as i32;
    // SAFETY: a DIB section of exactly w*h*4 bytes is created, filled and released.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            for (d, s) in dst.chunks_exact_mut(4).zip(c.pm.data().chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
            let old = SelectObject(mem, bmp as HGDIOBJ);
            let pos = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hw.h(), screen, &pos, &size, mem, &src, 0, &blend, ULW_ALPHA);
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
        }
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

/// A native context menu at the cursor; returns the chosen id (0 = none).
pub fn popup_menu(items: &[(u32, &str, bool)], at: (i32, i32)) -> u32 {
    // SAFETY: a temporary menu owned and destroyed here.
    unsafe {
        let m = CreatePopupMenu();
        for (id, label, checked) in items {
            if *id == 0 {
                AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            } else {
                let w = wide(label);
                AppendMenuW(m, MF_STRING | if *checked { MF_CHECKED } else { 0 }, *id as usize, w.as_ptr());
            }
        }
        let o = owner().h();
        SetForegroundWindow(o);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.0, at.1, 0, o, std::ptr::null());
        PostMessageW(o, WM_NULL, 0, 0);
        DestroyMenu(m);
        r as u32
    }
}

pub fn foreground() -> Hw {
    // SAFETY: plain query.
    Hw(unsafe { GetForegroundWindow() } as isize)
}


//! Second AppKit part: images, image views, boxes, pop-up buttons, segmented controls,
//! stack views, view controllers, storyboards, toolbars, the status bar (Windows tray),
//! workspace, cursors and global hot keys (Carbon).

use super::*;
use crate::macrt::objc::car::{self, Bitmap, Catalog};
use crate::macrt::objc::found2::{any, get, put, set_any, shared};
use std::path::{Path, PathBuf};

const LABEL: [f64; 4] = [0.0, 0.0, 0.0, 0.85];

// ---------------------------------------------------------------- NSImage

pub struct ImageData {
    pub name: String,
    reps: Vec<Bitmap>,
    size: Size,
    pub template: bool,
    cache: Vec<((usize, usize, u32), std::sync::Arc<Vec<u8>>)>,
}

impl ImageData {
    fn new(name: &str, reps: Vec<Bitmap>) -> ImageData {
        let size = reps.iter().map(|r| Size { w: r.w as f64 / r.scale, h: r.h as f64 / r.scale }).next().unwrap_or_default();
        ImageData { name: name.into(), reps, size, template: name.ends_with("Template"), cache: Vec::new() }
    }
    /// Premultiplied BGRA of the image scaled to `w`×`h` pixels.
    fn scaled(&mut self, w: usize, h: usize, tint: Option<[f64; 4]>) -> Option<std::sync::Arc<Vec<u8>>> {
        let key = (w, h, tint.map_or(0, |t| win::rgb(t) | ((t[3] * 255.0) as u32) << 24));
        if let Some(c) = self.cache.iter().find(|c| c.0 == key) {
            return Some(c.1.clone());
        }
        let rep = self.reps.iter().filter(|r| r.w >= w && r.h >= h).min_by_key(|r| r.w).or(self.reps.iter().max_by_key(|r| r.w))?;
        let mut px = if (rep.w, rep.h) == (w, h) {
            rep.bgra.clone()
        } else {
            let src = image::RgbaImage::from_raw(rep.w as u32, rep.h as u32, rep.bgra.clone())?;
            image::imageops::resize(&src, w as u32, h as u32, image::imageops::FilterType::Triangle).into_raw()
        };
        if let Some(t) = tint {
            for p in px.as_chunks_mut::<4>().0 {
                let a = p[3] as f64 * t[3];
                *p = [(t[2] * a) as u8, (t[1] * a) as u8, (t[0] * a) as u8, a as u8];
            }
        }
        let px = std::sync::Arc::new(px);
        if self.cache.len() >= 8 {
            self.cache.remove(0);
        }
        self.cache.push((key, px.clone()));
        Some(px)
    }
}

fn image_is_gray(o: Id) -> bool {
    any(o, |i: &mut ImageData| i.template || i.reps.iter().all(|r| r.gray)).unwrap_or(false)
}
/// Premultiplied BGRA of an image, scaled.
pub fn pixels(o: Id, w: usize, h: usize, tint: Option<[f64; 4]>) -> Option<std::sync::Arc<Vec<u8>>> {
    any(o, |i: &mut ImageData| i.scaled(w, h, tint)).flatten()
}
pub fn is_template(o: Id) -> bool {
    any(o, |i: &mut ImageData| i.template).unwrap_or(false)
}
/// The largest picture of an image.
pub fn best_rep(o: Id) -> Option<Bitmap> {
    any(o, |i: &mut ImageData| i.reps.iter().max_by_key(|r| r.w).cloned()).flatten()
}
/// A new NSImage (+1).
pub fn image_of(b: Bitmap) -> Id {
    let o = create_instance(host_class("NSImage"), 0);
    set_any(o, ImageData::new("", vec![b]));
    o
}
pub fn image_size(o: Id) -> Size {
    any(o, |i: &mut ImageData| i.size).unwrap_or_default()
}

fn resources_dir() -> PathBuf {
    foundation::resources_of(0)
}

static CATALOGS: Mutex<Vec<(PathBuf, Option<Catalog>)>> = Mutex::new(Vec::new());

fn catalog<R>(dir: &Path, f: impl FnOnce(&Catalog) -> R) -> Option<R> {
    let file = dir.join("Assets.car");
    let mut g = CATALOGS.lock().unwrap_or_else(|e| e.into_inner());
    if !g.iter().any(|c| c.0 == file) {
        let c = std::fs::read(&file).ok().and_then(Catalog::parse);
        g.push((file.clone(), c));
    }
    g.iter().find(|c| c.0 == file)?.1.as_ref().map(f)
}

/// Named colour of the app's asset catalog.
pub fn catalog_color(name: &str) -> Option<[f64; 4]> {
    catalog(&resources_dir(), |c| c.color(name))?
}
/// SF symbol, drawn by Machdock (0 for an empty name).
pub fn symbol_image(name: &str) -> Id {
    if name.is_empty() {
        return 0;
    }
    let key = format!("sf:{name}");
    if let Some(p) = app(|a| a.images.get(&key).copied()) {
        return p;
    }
    let Some(b) = super::quartz::sf_symbol(name) else { return 0 };
    let o = create_instance(host_class("NSImage"), 0);
    let mut d = ImageData::new(name, vec![b]);
    d.template = true;
    set_any(o, d);
    app(|a| a.images.insert(key, o));
    o
}
extern "sysv64" fn im_symbol(_c: usize, _s: Sel, n: Id, _d: Id) -> Id {
    symbol_image(&nsstr(n))
}

fn icns_reps(p: &Path) -> Vec<Bitmap> {
    let Some(i) = crate::icon::load_icns(p) else { return Vec::new() };
    let mut bgra = i.rgba;
    for p in bgra.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *p;
        let m = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
        *p = [m(b), m(g), m(r), a];
    }
    let scale = (i.width as f64 / 128.0).max(1.0);
    vec![Bitmap { w: i.width as usize, h: i.height as usize, scale, bgra, gray: false }]
}

fn file_reps(p: &Path) -> Vec<Bitmap> {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("icns")) {
        return icns_reps(p);
    }
    let mut v = Vec::new();
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for (suffix, scale) in [("", 1.0), ("@2x", 2.0)] {
        if let Ok(b) = std::fs::read(p.with_file_name(format!("{stem}{suffix}{ext}"))) {
            v.extend(car::from_file_bytes(&b, scale));
        }
    }
    v
}

fn app_icon_reps() -> Vec<Bitmap> {
    let n = foundation::info_string("CFBundleIconFile").unwrap_or_else(|| "AppIcon".into());
    icns_reps(&resources_dir().join(format!("{}.icns", n.trim_end_matches(".icns"))))
}

/// Adds a drawn or converted picture to an image object.
pub fn image_add(o: Id, b: Bitmap) {
    if any(o, |_: &mut ImageData| ()).is_none() {
        set_any(o, ImageData::new("", Vec::new()));
    }
    any(o, |i: &mut ImageData| {
        if i.size.w <= 0.0 {
            i.size = Size { w: b.w as f64 / b.scale, h: b.h as f64 / b.scale };
        }
        i.reps = vec![b];
        i.cache.clear();
    });
}
/// Largest picture of an image object.
pub fn image_rep(o: Id) -> Option<Bitmap> {
    any(o, |i: &mut ImageData| i.reps.iter().max_by_key(|r| r.w).cloned()).flatten()
}

/// `[NSImage imageNamed:]` (0 when there is no such image).
pub fn image_named(name: &str) -> Id {
    image_in(0, name)
}
/// Picture of a bundle (0: the app).
pub fn image_in(bundle: Id, name: &str) -> Id {
    let res = foundation::resources_of(bundle);
    let key = if res == resources_dir() { format!("image:{name}") } else { format!("image:{}:{name}", res.display()) };
    if let Some(p) = app(|a| a.images.get(&key).copied()) {
        return p;
    }
    let mut reps = catalog(&res, |c| c.image(name)).unwrap_or_default();
    if reps.is_empty() && matches!(name, "NSApplicationIcon" | "AppIcon") {
        reps = app_icon_reps();
    }
    if reps.is_empty() {
        for ext in ["", ".png", ".icns", ".jpg", ".jpeg"] {
            let p = res.join(format!("{name}{ext}"));
            if p.is_file() || p.with_file_name(format!("{name}@2x{ext}")).is_file() && !ext.is_empty() {
                reps = file_reps(&p);
                break;
            }
        }
    }
    if reps.is_empty() {
        reps.extend(super::quartz::symbol(name));
    }
    if reps.is_empty() {
        if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
            eprintln!("[bild] „{name}“ gibt es nicht");
        }
        return 0;
    }
    let o = create_instance(host_class("NSImage"), 0);
    set_any(o, ImageData::new(name, reps));
    app(|a| a.images.insert(key, o));
    o
}

/// For the Swift layer: picture by name as an owned object; a picture object taking over another one.
extern "sysv64" fn wm_image_object(n: *const std::ffi::c_char) -> Id {
    // SAFETY: C string from our own Swift library.
    let name = unsafe { std::ffi::CStr::from_ptr(n) }.to_string_lossy().into_owned();
    match image_named(&name) {
        0 => im_init_size(send0(host_class("NSImage"), sel!("alloc")), sel!("initWithSize:"), Size { w: 16.0, h: 16.0 }),
        o => retain(o),
    }
}
extern "sysv64" fn im_init_copy(o: Id, _s: Sel, other: Id) -> Id {
    release(o);
    other
}
extern "sysv64" fn bu_image(o: Id, _s: Sel, n: Id) -> Id {
    image_in(o, &nsstr(n))
}
extern "sysv64" fn im_in_bundle(_c: usize, _s: Sel, b: Id, n: Id) -> Id {
    let p = image_in(b, &nsstr(n));
    if p != 0 { p } else { make_empty_image() }
}
fn make_empty_image() -> Id {
    send0(send0(host_class("NSImage"), sel!("alloc")), sel!("init"))
}
extern "sysv64" fn mi_section(c: usize, _s: Sel, title: Id) -> Id {
    let i = send0(send0(c, sel!("alloc")), sel!("init"));
    send1(i, sel!("setTitle:"), title);
    send1(i, sel!("setEnabled:"), 0);
    ar(i)
}
/// Named colour of a bundle's asset catalog (0: the app).
pub fn color_in(bundle: Id, name: &str) -> Option<[f64; 4]> {
    catalog(&foundation::resources_of(bundle), |c| c.color(name))?
}
extern "sysv64" fn im_named(_c: usize, _s: Sel, n: Id) -> Id {
    image_named(&nsstr(n))
}
fn im_fill(o: Id, reps: Vec<Bitmap>) -> Id {
    if reps.is_empty() {
        release(o);
        return 0;
    }
    set_any(o, ImageData::new("", reps));
    o
}
extern "sysv64" fn im_init_file(o: Id, _s: Sel, p: Id) -> Id {
    im_fill(o, file_reps(&found2::to_win(&nsstr(p))))
}
extern "sysv64" fn im_init_url(o: Id, _s: Sel, u: Id) -> Id {
    im_fill(o, file_reps(&found2::to_win(&nsstr(send0(u, sel!("path"))))))
}
extern "sysv64" fn im_init_data(o: Id, _s: Sel, d: Id) -> Id {
    im_fill(o, car::from_file_bytes(&found2::data_bytes(d), 1.0).into_iter().collect())
}
extern "sysv64" fn im_init_size(o: Id, _s: Sel, size: Size) -> Id {
    let mut i = ImageData::new("", Vec::new());
    i.size = size;
    set_any(o, i);
    o
}
extern "sysv64" fn im_size(o: Id, _s: Sel) -> Size {
    image_size(o)
}
extern "sysv64" fn im_set_size(o: Id, _s: Sel, s: Size) {
    any(o, |i: &mut ImageData| i.size = s);
}
extern "sysv64" fn im_set_template(o: Id, _s: Sel, b: u64) {
    any(o, |i: &mut ImageData| i.template = b & 0xFF != 0);
}
extern "sysv64" fn im_template(o: Id, _s: Sel) -> i8 {
    any(o, |i: &mut ImageData| i.template).unwrap_or(false) as i8
}
extern "sysv64" fn im_name(o: Id, _s: Sel) -> Id {
    str_ar(&any(o, |i: &mut ImageData| i.name.clone()).unwrap_or_default())
}
extern "sysv64" fn im_draw(o: Id, _s: Sel, r: Rect) {
    let _ = with_ctx(|g| {
        let p = g.px_rect(r);
        g.clip_gdi(true);
        blit(o, g.hdc, p.left, p.top, p.right - p.left, p.bottom - p.top, None);
        g.clip_gdi(false);
    });
}
extern "sysv64" fn im_draw_op(o: Id, s: Sel, r: Rect, _op: u64, _frac: f64) {
    im_draw(o, s, r)
}

/// Draws the image into a pixel rectangle.
pub fn blit(img: Id, hdc: usize, x: i32, y: i32, w: i32, h: i32, tint: Option<[f64; 4]>) {
    if w <= 0 || h <= 0 || w > 16_000 || h > 16_000 {
        return;
    }
    let Some(px) = any(img, |i: &mut ImageData| i.scaled(w as usize, h as usize, tint)).flatten() else { return };
    // SAFETY: DIB section of exactly w*h*4 bytes, filled completely before use.
    unsafe {
        let mem = CreateCompatibleDC(hdc as HDC);
        let Some((bmp, bits)) = dib(mem, w, h) else {
            DeleteDC(mem);
            return;
        };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits, px.len().min(w as usize * h as usize * 4));
        let old = SelectObject(mem, bmp as HGDIOBJ);
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        AlphaBlend(hdc as HDC, x, y, w, h, mem, 0, 0, w, h, bf);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
    }
}
/// 32-bit top-down DIB section.
pub fn dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    // SAFETY: valid header; the bits belong to the returned bitmap.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let b = CreateDIBSection(dc, &bi, 0, &mut bits, std::ptr::null_mut(), 0);
        if b.is_null() || bits.is_null() { None } else { Some((b, bits as *mut u8)) }
    }
}

// ---------------------------------------------------------------- painting of simple views

/// Whether Machdock paints this view itself (no native control).
pub fn is_painted(d: &ViewData) -> bool {
    match d.kind {
        Kind::Image | Kind::Segmented => true,
        Kind::Slider | Kind::Stepper | Kind::Progress | Kind::Scroller | Kind::Table | Kind::Header | Kind::TextView => true,
        Kind::Box => d.fill.is_some() || d.box_type != 4,
        Kind::TextField => !is_edit(d),
        Kind::Button => d.btn_type == 8 || !d.bordered && matches!(d.btn_type, 0 | 5 | 7),
        _ => false,
    }
}

pub fn blend(c: [f64; 4], over: [f64; 4]) -> [f64; 4] {
    let a = c[3];
    [0, 1, 2, 3].map(|i| if i == 3 { 1.0 } else { c[i] * a + over[i] * (1.0 - a) })
}

/// Colour behind a control: the nearest filled box, else the window.
pub fn backdrop(v: Id) -> Option<[f64; 4]> {
    let mut p = vread(v, |d| d.superview);
    let w = vread(v, |d| d.window);
    let base = wread(w, |d| d.bg);
    for _ in 0..200 {
        if p == 0 {
            break;
        }
        let (fill, sup, plain_box) = vread(p, |d| (d.fill, d.superview, d.kind == Kind::Box && d.box_type == 0));
        if fill.is_some() {
            return fill.map(|f| blend(f, base.unwrap_or([0.94, 0.94, 0.94, 1.0])));
        }
        if plain_box {
            return Some(blend([0.0, 0.0, 0.0, 0.04], base.unwrap_or([0.94, 0.94, 0.94, 1.0])));
        }
        p = sup;
    }
    base
}

/// Fills the area of `v` with everything that lies behind it.
pub fn paint_behind(v: Id, hdc: usize, s: f64) {
    let (w, at, f) = vread(v, |d| (d.window, d.abs, d.frame));
    let roots = wread(w, |d| vec![d.content, d.toolbar_view]);
    fn walk(v: Id, stop: Id, out: &mut Vec<Id>) -> bool {
        if v == 0 || v == stop {
            return v == stop && v != 0;
        }
        let (hidden, painted, subs) = vread(v, |d| (d.hidden, is_painted(d), d.subviews.clone()));
        if hidden {
            return false;
        }
        let n = out.len();
        if painted || guest_implements(v, sel!("drawRect:")) {
            out.push(v);
        }
        for c in subs {
            let before = out.len();
            if walk(c, stop, out) {
                // what neighbours draw themselves is not needed (and would be slow in long lists)
                let mut i = 0;
                out.retain(|x| {
                    i += 1;
                    i <= n + 1 || i > before || vread(*x, is_painted)
                });
                return true;
            }
        }
        false
    }
    let mut below = Vec::new();
    for r in roots {
        if walk(r, v, &mut below) {
            break;
        }
    }
    for b in below {
        let (a, g) = vread(b, |d| (d.abs, d.frame));
        if a.0 < at.0 + f.w + 200.0 && at.0 < a.0 + g.w + 200.0 && a.1 < at.1 + f.h && at.1 < a.1 + g.h {
            let off = vread(v, |d| if d.kind == Kind::TextField { d.draw_dx } else { 0.0 });
            if guest_implements(b, sel!("drawRect:")) {
                let flipped = vread(b, |d| d.flipped);
                let (dx, dy) = (((a.0 - at.0 + off) * s).round() as i32, ((a.1 - at.1) * s).round() as i32);
                let (pw, ph) = ((g.w * s).round() as i32, (g.h * s).round() as i32);
                if let Some((id, mem)) = super::quartz::begin(pw, ph, s, g.h, flipped) {
                    // SAFETY: both bitmaps are alive; the guest draws into ours.
                    unsafe { BitBlt(mem as HDC, 0, 0, pw, ph, hdc as HDC, dx, dy, SRCCOPY) };
                    send_v_rect(b, sel!("drawRect:"), Rect { x: 0.0, y: 0.0, w: g.w, h: g.h });
                    super::quartz::end(id, |dc| {
                        // SAFETY: as above.
                        unsafe { BitBlt(hdc as HDC, dx, dy, pw, ph, dc as HDC, 0, 0, SRCCOPY) };
                    });
                }
                continue;
            }
            paint_simple(b, hdc, ((a.0 - at.0 + off) * s).round() as i32, ((a.1 - at.1) * s).round() as i32, s);
        }
    }
}

pub fn fill_round(hdc: usize, r: RECT, dia: i32, fill: [f64; 4], line: Option<[f64; 4]>) {
    super::quartz::px_round(hdc, r, dia as f64 / 2.0, fill, line);
}

pub fn text_at(hdc: usize, t: &str, r: &mut RECT, f: FontSpec, color: [f64; 4], flags: u32, s: f64) {
    let wt = wide(t);
    // SAFETY: font selected and restored; text buffer valid.
    unsafe {
        let dc = hdc as HDC;
        let old = SelectObject(dc, win::font(f.size, f.bold, f.mono, s) as HGDIOBJ);
        SetBkMode(dc, 1);
        SetTextColor(dc, win::rgb(color));
        DrawTextW(dc, wt.as_ptr(), (wt.len() - 1) as i32, r, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}

/// A label wraps when its frame has room for more than one line.
pub fn wraps(d: &ViewData) -> bool {
    d.text.contains('\n') || d.frame.h >= view_font(d).size * 2.3
}

/// Draws an image view, box, label or segmented control at a pixel position.
pub fn paint_simple(v: Id, hdc: usize, x: i32, y: i32, s: f64) {
    struct Snap {
        kind: Kind,
        f: Rect,
        text: String,
        font: FontSpec,
        color: Option<[f64; 4]>,
        align: u64,
        image: Id,
        scale: i64,
        fill: Option<[f64; 4]>,
        box_type: u64,
        bordered: bool,
        enabled: bool,
        wrap: bool,
        bg: bool,
        img_pos: u64,
    }
    let Some(d) = vread(v, |d| {
        Some(Snap {
            kind: d.kind,
            f: d.frame,
            text: d.text.clone(),
            font: view_font(d),
            color: d.text_color,
            align: d.alignment,
            image: d.image,
            scale: d.state,
            fill: d.fill,
            box_type: d.box_type,
            bordered: d.bordered,
            enabled: d.enabled,
            wrap: wraps(d),
            bg: d.draws_bg && !d.clear_bg,
            img_pos: d.img_pos,
        })
    }) else {
        return;
    };
    let (w, h) = ((d.f.w * s).round() as i32, (d.f.h * s).round() as i32);
    let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    let back = || backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    match d.kind {
        Kind::Box => match (d.box_type, d.fill) {
            (4, Some(c)) => {
                let c = blend(c, back());
                // SAFETY: fill with a cached brush.
                unsafe { FillRect(hdc as HDC, &r, brush(c) as HBRUSH) };
                if d.bordered {
                    // SAFETY: as above.
                    unsafe { FrameRect(hdc as HDC, &r, brush(blend([0.0, 0.0, 0.0, 0.15], c)) as HBRUSH) };
                }
            }
            (2, _) => {
                let mut l = r;
                if w >= h {
                    l.top += h / 2;
                    l.bottom = l.top + 1;
                } else {
                    l.left += w / 2;
                    l.right = l.left + 1;
                }
                // SAFETY: as above.
                unsafe { FillRect(hdc as HDC, &l, brush(blend([0.0, 0.0, 0.0, 0.15], back())) as HBRUSH) };
            }
            (4, None) => {}
            _ => {
                let mut b = r;
                if !d.text.is_empty() {
                    let mut t = r;
                    t.left += (8.0 * s) as i32;
                    text_at(hdc, &d.text, &mut t, FontSpec { size: 11.0, ..d.font }, blend([0.0, 0.0, 0.0, 0.6], back()), DT_SINGLELINE, s);
                    b.top += (16.0 * s) as i32;
                }
                let bg = back();
                fill_round(hdc, b, (10.0 * s) as i32, blend([0.0, 0.0, 0.0, 0.04], bg), Some(blend([0.0, 0.0, 0.0, 0.12], bg)));
            }
        },
        Kind::Image if d.image != 0 => {
            let sz = image_size(d.image);
            if sz.w <= 0.0 || sz.h <= 0.0 {
                return;
            }
            let fit = (d.f.w / sz.w).min(d.f.h / sz.h);
            let (iw, ih) = match d.scale {
                0 => (sz.w * fit.min(1.0), sz.h * fit.min(1.0)),
                1 => (d.f.w, d.f.h),
                2 => (sz.w, sz.h),
                _ => (sz.w * fit, sz.h * fit),
            };
            let (pw, ph) = ((iw * s).round() as i32, (ih * s).round() as i32);
            let template = any(d.image, |i: &mut ImageData| i.template).unwrap_or(false);
            blit(d.image, hdc, x + (w - pw) / 2, y + (h - ph) / 2, pw, ph, template.then(|| d.color.unwrap_or(LABEL)));
        }
        Kind::TextField => {
            if d.bg {
                // SAFETY: as above.
                unsafe { FillRect(hdc as HDC, &r, brush(d.fill.map_or([1.0; 4], |c| blend(c, back()))) as HBRUSH) };
            }
            let extra = (vread(v, |d| d.draw_dx) * s) as i32;
            let pad = (2.0 * s) as i32;
            let (l, rr) = match d.align {
                1 => (extra, 0),
                2 => (extra, extra),
                _ => (0, extra),
            };
            let mut t = RECT { left: x + pad - l, right: x + w - pad + rr, ..r };
            let mut flags = match d.align {
                2 => DT_CENTER,
                1 => DT_RIGHT,
                _ => 0,
            };
            flags |= if d.wrap { DT_WORDBREAK } else { DT_SINGLELINE | DT_VCENTER };
            let c = d.color.unwrap_or(LABEL);
            let c = blend(if d.enabled { c } else { [c[0], c[1], c[2], c[3] * 0.4] }, back());
            let mut font = d.font;
            if !d.wrap {
                // Windows fonts run a little wider than Apple's: squeeze instead of cutting off
                let need = win::measure(&d.text, font.size, font.bold, font.mono).0;
                let room = (t.right - t.left) as f64 / s;
                if need > room && room > 0.0 {
                    font.size *= (room / need).max(0.82);
                    flags |= 0x8000; // DT_END_ELLIPSIS
                }
            }
            text_at(hdc, &d.text, &mut t, font, c, flags, s);
        }
        Kind::Segmented => paint_segments(v, hdc, r, s),
        Kind::Button if vread(v, |d| d.btn_type) == 8 => {
            let on = d.scale != 0;
            let (bw, bh) = ((36.0 * s).round() as i32, (20.0 * s).round() as i32);
            let b = RECT { left: x + (w - bw) / 2, top: y + (h - bh) / 2, right: x + (w - bw) / 2 + bw, bottom: y + (h - bh) / 2 + bh };
            let mut c = if on { [0.0, 0.478, 1.0, 1.0] } else { [0.0, 0.0, 0.0, 0.16] };
            let mut knob = [1.0; 4];
            if !d.enabled {
                c[3] *= 0.5;
                knob[3] = 0.8;
            }
            fill_round(hdc, b, bh, c, None);
            let m = (2.0 * s).round() as i32;
            let k = bh - 2 * m;
            let left = if on { b.right - m - k } else { b.left + m };
            fill_round(hdc, RECT { left, right: left + k, top: b.top + m, bottom: b.top + m + k }, k, knob, None);
        }
        Kind::Button if d.img_pos == 5 && d.image != 0 && !d.text.is_empty() && is_borderless(v) => {
            // toolbar tab: picture above its title, the chosen one on a soft plate
            let on = d.scale != 0;
            if on {
                fill_round(hdc, r, (12.0 * s) as i32, blend([0.0, 0.0, 0.0, 0.08], back()), None);
            }
            let ink = blend(if on { [0.0, 0.478, 1.0, 1.0] } else { [0.0, 0.0, 0.0, 0.6] }, back());
            let sz = image_size(d.image);
            let room = d.f.h - 18.0;
            let fit = (room / sz.h.max(1.0)).min((d.f.w - 8.0) / sz.w.max(1.0)).min(1.0);
            let (pw, ph) = ((sz.w * fit * s).round() as i32, (sz.h * fit * s).round() as i32);
            let gray = image_is_gray(d.image);
            blit(d.image, hdc, x + (w - pw) / 2, y + (3.0 * s) as i32 + ((room * s) as i32 - ph) / 2, pw, ph, gray.then_some(ink));
            let mut t = RECT { top: r.bottom - (16.0 * s) as i32, ..r };
            text_at(hdc, &d.text, &mut t, d.font, ink, DT_CENTER | DT_SINGLELINE | DT_NOCLIP, s);
        }
        Kind::Button if is_borderless(v) => {
            let ink = blend(if d.enabled { d.color.unwrap_or(LABEL) } else { [0.0, 0.0, 0.0, 0.3] }, back());
            let sz = image_size(d.image);
            if d.image != 0 && sz.w > 0.0 && sz.h > 0.0 {
                let fit = (d.f.w / sz.w).min(d.f.h / sz.h).min(1.0);
                let (pw, ph) = ((sz.w * fit * s).round() as i32, (sz.h * fit * s).round() as i32);
                let template = any(d.image, |i: &mut ImageData| i.template).unwrap_or(false);
                blit(d.image, hdc, x + (w - pw) / 2, y + (h - ph) / 2, pw, ph, template.then_some(ink));
            } else {
                let mut t = r;
                text_at(hdc, &d.text, &mut t, d.font, ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP, s);
            }
        }
        k => super::extra::paint(v, k, hdc, r, s),
    }
}

fn is_borderless(v: Id) -> bool {
    vread(v, is_painted)
}
/// Painted labels, images and boxes let the mouse through unless the app wants it.
pub fn takes_mouse(v: Id) -> bool {
    let (painted, kind, cursor, custom) = vread(v, |d| (is_painted(d), d.kind, d.cursor, d.custom));
    !painted
        || custom
        || cursor != 0
        || matches!(kind, Kind::Segmented | Kind::Button | Kind::Slider | Kind::Stepper | Kind::Scroller | Kind::Table | Kind::TextView)
        || super::extra::has_gestures(v)
        || ["mouseDown:", "mouseUp:", "rightMouseDown:"].iter().any(|s| guest_implements(v, sel_intern(s.as_bytes())))
}
/// Mouse button released over a painted control.
pub fn released(v: Id, x: i32, y: i32) {
    let (painted, kind, hw, f, enabled) = vread(v, |d| (is_painted(d), d.kind, d.hwnd, d.frame, d.enabled));
    let s = win::scale_of(hw);
    let (x, y) = (x as f64 / s, y as f64 / s);
    if !painted || !enabled || x < 0.0 || y < 0.0 || x >= f.w || y >= f.h {
        return;
    }
    match kind {
        Kind::Segmented => segment_click(v, x),
        Kind::Button => click_control(v, false),
        _ => {}
    }
}

/// Pixel-independent x ranges of the segments.
fn segment_ranges(d: &ViewData) -> Vec<(f64, f64)> {
    let n = d.segments.len();
    if n == 0 {
        return Vec::new();
    }
    let fixed: f64 = d.segments.iter().map(|s| s.width).sum();
    let auto = d.segments.iter().filter(|s| s.width <= 0.0).count();
    let total = d.frame.w - 4.0;
    let share = if auto > 0 { ((total - fixed) / auto as f64).max(0.0) } else { 0.0 };
    let mut x = 2.0;
    d.segments
        .iter()
        .map(|s| {
            let w = if s.width > 0.0 { s.width } else { share };
            x += w;
            (x - w, x)
        })
        .collect()
}

fn paint_segments(v: Id, hdc: usize, r: RECT, s: f64) {
    let (ranges, labels, sel_, font, enabled) =
        vread(v, |d| (segment_ranges(d), d.segments.iter().map(|s| (s.label.clone(), s.image)).collect::<Vec<_>>(), d.selected, view_font(d), d.enabled));
    let bg = backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    let mid = (r.top + r.bottom) / 2;
    let half = (11.0 * s) as i32;
    let rad = (12.0 * s) as i32;
    let bar = RECT { left: r.left + (2.0 * s) as i32, right: r.right - (2.0 * s) as i32, top: (mid - half).max(r.top), bottom: (mid + half).min(r.bottom) };
    fill_round(hdc, bar, rad, blend([0.0, 0.0, 0.0, 0.06], bg), None);
    for (i, ((a, b), (label, img))) in ranges.into_iter().zip(labels).enumerate() {
        let mut c = RECT { left: r.left + (a * s) as i32, right: r.left + (b * s) as i32, ..bar };
        if i as i64 == sel_ {
            let m = (1.5 * s).round() as i32;
            let k = RECT { left: c.left + m, right: c.right - m, top: c.top + m, bottom: c.bottom - m };
            fill_round(hdc, k, rad - m, [1.0; 4], Some(blend([0.0, 0.0, 0.0, 0.12], bg)));
        }
        if label.is_empty() && img != 0 {
            let z = (14.0 * s) as i32;
            blit(img, hdc, (c.left + c.right - z) / 2, (c.top + c.bottom - z) / 2, z, z, image_is_gray(img).then_some(LABEL));
        } else {
            let ink = if enabled { LABEL } else { [0.0, 0.0, 0.0, 0.3] };
            text_at(hdc, &label, &mut c, font, blend(ink, [1.0; 4]), DT_SINGLELINE | DT_CENTER | DT_VCENTER, s);
        }
    }
}

/// Mouse button released over a segmented control.
pub fn segment_click(v: Id, x: f64) {
    let hit = vread(v, |d| segment_ranges(d).iter().position(|r| x >= r.0 && x < r.1).filter(|_| d.enabled).map(|i| i as i64 + 1));
    if let Some(i) = hit {
        vwrite(v, |d| d.selected = i - 1);
        repaint(v);
        kvc::control_changed(v);
        let (t, a) = vread(v, |d| (d.target, d.action));
        if a != 0 {
            send_action(a, t, v);
        }
    }
}

/// Repaint a view painted by Machdock.
pub fn repaint(v: Id) {
    let hw = vread(v, |d| d.hwnd);
    if hw != 0 {
        // SAFETY: own child window.
        unsafe { InvalidateRect(h(hw), std::ptr::null(), 0) };
    }
}

// ---------------------------------------------------------------- view methods

extern "sysv64" fn zero(_o: Id, _s: Sel) -> usize {
    0
}
extern "sysv64" fn yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn fzero(_o: Id, _s: Sel) -> f64 {
    0.0
}
extern "sysv64" fn ignore(_o: Id, _s: Sel, _a: usize, _b: usize) {}
extern "sysv64" fn ignore_f(_o: Id, _s: Sel, _a: f64) {}
extern "sysv64" fn ignore_ff(_o: Id, _s: Sel, _a: f32, _b: usize) {}
extern "sysv64" fn init_coder(o: Id, _s: Sel, _c: Id) -> Id {
    o
}
extern "sysv64" fn v_add_cursor(o: Id, _s: Sel, _r: Rect, c: Id) {
    let n = cursor_id(c);
    vwrite(o, |d| d.cursor = n);
}
extern "sysv64" fn v_discard_cursors(o: Id, _s: Sel) {
    vwrite(o, |d| d.cursor = 0);
}
extern "sysv64" fn v_set_image(o: Id, _s: Sel, img: Id) {
    retain(img);
    let old = vwrite(o, |d| std::mem::replace(&mut d.image, img));
    release(old);
    repaint(o);
    status_changed(o);
}
extern "sysv64" fn v_image(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.image)
}
extern "sysv64" fn iv_set_scaling(o: Id, _s: Sel, n: i64) {
    vwrite(o, |d| d.state = n);
    repaint(o);
}
extern "sysv64" fn iv_scaling(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.state)
}
extern "sysv64" fn iv_with_image(c: usize, _s: Sel, img: Id) -> Id {
    let sz = image_size(img);
    let o = send_id_rect(send0(c, sel!("alloc")), sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: sz.w, h: sz.h });
    v_set_image(o, 0, img);
    ar(o)
}
extern "sysv64" fn set_tint(o: Id, _s: Sel, c: Id) {
    let c = color_of(c);
    vwrite(o, |d| d.text_color = c);
    repaint(o);
}
extern "sysv64" fn bx_set_fill(o: Id, _s: Sel, c: Id) {
    let c = color_of(c);
    vwrite(o, |d| d.fill = c);
    repaint(o);
}
extern "sysv64" fn bx_set_type(o: Id, _s: Sel, t: u64) {
    vwrite(o, |d| d.box_type = t);
    repaint(o);
}
extern "sysv64" fn bx_content(o: Id, _s: Sel) -> Id {
    vread(o, |d| d.subviews.first().copied().unwrap_or(0))
}
extern "sysv64" fn bx_set_content(o: Id, _s: Sel, v: Id) {
    for c in vread(o, |d| d.subviews.clone()) {
        remove_from_superview(c);
    }
    add_subview(o, v);
}

// ---------------------------------------------------------------- NSStackView

/// Simple stacking of the arranged views (for stacks filled by code).
pub fn stack_layout(o: Id) {
    let (subs, vertical, gap, size) = vread(o, |d| (d.subviews.clone(), d.state == 1, d.gap, (d.frame.w, d.frame.h)));
    let mut at = 0.0;
    for c in subs {
        if vread(c, |d| d.hidden) {
            continue;
        }
        let mut f = vread(c, |d| d.frame);
        if (f.w == 0.0 || f.h == 0.0) && vread(c, |d| d.kind != Kind::Plain) {
            send0(c, sel!("sizeToFit"));
            f = vread(c, |d| d.frame);
        }
        let r = if vertical {
            Rect { x: 0.0, y: size.1 - at - f.h, ..f }
        } else {
            Rect { x: at, y: (size.1 - f.h) / 2.0, ..f }
        };
        at += if vertical { f.h } else { f.w } + gap;
        set_view_frame(c, r);
    }
}
pub fn stack_add(o: Id, v: Id) {
    sv_add(o, 0, v)
}
extern "sysv64" fn sv_add(o: Id, _s: Sel, v: Id) {
    add_subview(o, v);
    stack_layout(o);
}
extern "sysv64" fn sv_set_orientation(o: Id, _s: Sel, n: i64) {
    vwrite(o, |d| d.state = n);
    stack_layout(o);
}
extern "sysv64" fn sv_set_spacing(o: Id, _s: Sel, g: f64) {
    vwrite(o, |d| d.gap = g);
    stack_layout(o);
}
extern "sysv64" fn sv_with_views(c: usize, _s: Sel, v: Id) -> Id {
    let o = send0(send0(c, sel!("alloc")), sel!("init"));
    for x in foundation::array_items(v) {
        add_subview(o, x);
    }
    stack_layout(o);
    ar(o)
}

// ---------------------------------------------------------------- NSPopUpButton

fn pop_items(o: Id) -> Vec<Id> {
    let m = vread(o, |d| d.menu);
    if m == 0 { Vec::new() } else { mread(m, |m| m.items.clone()) }
}
/// Writes entries and selection into the native control.
pub fn pop_sync(o: Id) {
    let (hw, at) = vread(o, |d| (d.hwnd, d.selected));
    if hw == 0 {
        return;
    }
    let titles: Vec<Vec<u16>> = pop_items(o).into_iter().map(|i| wide(&iread(i, |d| d.title.clone()))).collect();
    // SAFETY: messages to our own combo box with valid strings.
    unsafe {
        SendMessageW(h(hw), win::CB_RESETCONTENT, 0, 0);
        for t in &titles {
            SendMessageW(h(hw), win::CB_ADDSTRING, 0, t.as_ptr() as isize);
        }
        SendMessageW(h(hw), win::CB_SETCURSEL, at as usize, 0);
    }
}
pub fn pop_width(o: Id) -> f64 {
    let f = vread(o, |d| Some(view_font(d))).unwrap_or_default();
    pop_items(o).into_iter().map(|i| win::measure(&iread(i, |d| d.title.clone()), f.size, f.bold, f.mono).0).fold(40.0, f64::max) + 40.0
}
pub fn segments_width(o: Id) -> f64 {
    let (f, segs) = vread(o, |d| Some((view_font(d), d.segments.iter().map(|s| (s.label.clone(), s.width)).collect::<Vec<_>>()))).unwrap_or_default();
    segs.iter().map(|(l, w)| if *w > 0.0 { *w } else { win::measure(l, f.size, f.bold, f.mono).0.max(16.0) + 20.0 }).sum::<f64>() + 4.0
}
fn pop_menu(o: Id) -> Id {
    let m = vread(o, |d| d.menu);
    if m != 0 {
        return m;
    }
    let m = send0(send0(host_class("NSMenu"), sel!("alloc")), sel!("init"));
    vwrite(o, |d| {
        d.menu = m;
        d.selected = -1;
    });
    m
}
extern "sysv64" fn pop_init(o: Id, _s: Sel, f: Rect, pulls: u64) -> Id {
    let o = send_id_rect(o, sel!("initWithFrame:"), f);
    vwrite(o, |d| d.pulls_down = pulls & 0xFF != 0);
    pop_menu(o);
    o
}
extern "sysv64" fn pop_add(o: Id, _s: Sel, t: Id) {
    let m = pop_menu(o);
    send3(m, sel!("addItemWithTitle:action:keyEquivalent:"), t, 0, str_ar(""));
    vwrite(o, |d| d.selected = d.selected.max(0));
    pop_sync(o);
}
extern "sysv64" fn pop_add_all(o: Id, s: Sel, a: Id) {
    for t in foundation::array_items(a) {
        pop_add(o, s, t);
    }
}
extern "sysv64" fn pop_clear(o: Id, _s: Sel) {
    send0(pop_menu(o), sel!("removeAllItems"));
    vwrite(o, |d| d.selected = -1);
    pop_sync(o);
}
extern "sysv64" fn pop_get_menu(o: Id, _s: Sel) -> Id {
    if is_kind(o, "NSPopUpButton") { pop_menu(o) } else { vread(o, |d| d.menu) }
}
extern "sysv64" fn pop_set_menu(o: Id, _s: Sel, m: Id) {
    retain(m);
    let old = vwrite(o, |d| {
        d.selected = 0;
        std::mem::replace(&mut d.menu, m)
    });
    release(old);
    pop_sync(o);
}
extern "sysv64" fn pop_select(o: Id, _s: Sel, i: i64) {
    vwrite(o, |d| d.selected = i);
    pop_sync(o);
}
extern "sysv64" fn pop_index(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.selected)
}
extern "sysv64" fn pop_selected(o: Id, _s: Sel) -> Id {
    let i = vread(o, |d| d.selected);
    if i < 0 { 0 } else { pop_items(o).get(i as usize).copied().unwrap_or(0) }
}
extern "sysv64" fn pop_title(o: Id, s: Sel) -> Id {
    match pop_selected(o, s) {
        0 => 0,
        i => str_ar(&iread(i, |d| d.title.clone())),
    }
}
extern "sysv64" fn pop_sel_tag(o: Id, s: Sel) -> i64 {
    iread(pop_selected(o, s), |d| d.tag)
}
fn pop_find(o: Id, f: impl Fn(&ItemData) -> bool) -> i64 {
    pop_items(o).into_iter().position(|i| iread(i, &f)).map_or(-1, |p| p as i64)
}
extern "sysv64" fn pop_select_title(o: Id, s: Sel, t: Id) {
    let t = nsstr(t);
    pop_select(o, s, pop_find(o, |d| d.title == t))
}
extern "sysv64" fn pop_select_tag(o: Id, s: Sel, t: i64) -> i8 {
    let i = pop_find(o, |d| d.tag == t);
    if i >= 0 {
        pop_select(o, s, i);
    }
    (i >= 0) as i8
}
extern "sysv64" fn pop_select_item(o: Id, s: Sel, it: Id) {
    let i = pop_items(o).iter().position(|&x| x == it).map_or(-1, |p| p as i64);
    pop_select(o, s, i)
}
extern "sysv64" fn pop_array(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&pop_items(o)))
}
extern "sysv64" fn pop_count(o: Id, _s: Sel) -> i64 {
    pop_items(o).len() as i64
}
extern "sysv64" fn pop_item_at(o: Id, _s: Sel, i: i64) -> Id {
    pop_items(o).get(i.max(0) as usize).copied().unwrap_or(0)
}
extern "sysv64" fn pop_last(o: Id, _s: Sel) -> Id {
    pop_items(o).last().copied().unwrap_or(0)
}
extern "sysv64" fn pop_titles(o: Id, _s: Sel) -> Id {
    let t: Vec<Id> = pop_items(o).into_iter().map(|i| str_ar(&iread(i, |d| d.title.clone()))).collect();
    ar(foundation::new_array(&t))
}
/// The user picked an entry.
pub fn pop_picked(o: Id, i: i64) {
    vwrite(o, |d| d.selected = i);
    let it = pop_items(o).get(i.max(0) as usize).copied().unwrap_or(0);
    if iread(it, |d| d.action) != 0 {
        perform_item(it);
    }
    kvc::control_changed(o);
    let (t, a) = vread(o, |d| (d.target, d.action));
    if a != 0 {
        send_action(a, t, o);
    }
}

// ---------------------------------------------------------------- NSSegmentedControl

extern "sysv64" fn sg_selected(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.selected)
}
extern "sysv64" fn sg_select(o: Id, _s: Sel, i: i64) {
    vwrite(o, |d| d.selected = i);
    repaint(o);
}
extern "sysv64" fn sg_count(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.segments.len()) as i64
}
extern "sysv64" fn sg_set_count(o: Id, _s: Sel, n: i64) {
    vwrite(o, |d| d.segments.resize_with(n.clamp(0, 1000) as usize, Segment::default));
    repaint(o);
}
fn segment<R: Default>(o: Id, i: i64, f: impl FnOnce(&mut Segment) -> R) -> R {
    let r = vwrite(o, |d| d.segments.get_mut(i.max(0) as usize).map(f)).unwrap_or_default();
    repaint(o);
    r
}
pub extern "sysv64" fn sg_set_tag(o: Id, _s: Sel, t: i64, i: i64) {
    segment(o, i, |x| x.tag = t)
}
pub extern "sysv64" fn sg_tag(o: Id, _s: Sel, i: i64) -> i64 {
    segment(o, i, |x| x.tag)
}
pub extern "sysv64" fn sg_set_image(o: Id, _s: Sel, v: Id, i: i64) {
    retain(v);
    let old = segment(o, i, |x| std::mem::replace(&mut x.image, v));
    release(old);
}
pub extern "sysv64" fn sg_image(o: Id, _s: Sel, i: i64) -> Id {
    segment(o, i, |x| x.image)
}
extern "sysv64" fn sg_set_label(o: Id, _s: Sel, t: Id, i: i64) {
    let t = nsstr(t);
    segment(o, i, |x| x.label = t)
}
extern "sysv64" fn sg_label(o: Id, _s: Sel, i: i64) -> Id {
    str_ar(&segment(o, i, |x| x.label.clone()))
}
extern "sysv64" fn sg_set_width(o: Id, _s: Sel, w: f64, i: i64) {
    segment(o, i, |x| x.width = w)
}
extern "sysv64" fn sg_set_selected(o: Id, _s: Sel, b: u64, i: i64) {
    vwrite(o, |d| if b & 0xFF != 0 { d.selected = i } else if d.selected == i { d.selected = -1 });
    repaint(o);
}
extern "sysv64" fn sg_is_selected(o: Id, _s: Sel, i: i64) -> i8 {
    vread(o, |d| d.selected == i) as i8
}

// ---------------------------------------------------------------- NSViewController

#[derive(Default)]
struct VcData {
    dir: PathBuf,
    nib: String,
    externals: Vec<(Id, Id)>,
    view: Id,
    loading: bool,
    appeared: bool,
    children: Vec<Id>,
}
fn vc<R: Default>(o: Id, f: impl FnOnce(&mut VcData) -> R) -> R {
    if o == 0 {
        return R::default();
    }
    if any(o, |_: &mut VcData| ()).is_none() {
        set_any(o, VcData::default());
    }
    any(o, f).unwrap_or_default()
}
pub fn vc_set_nib(o: Id, dir: &Path, nib: &str) {
    vc(o, |d| {
        d.dir = dir.to_path_buf();
        d.nib = nib.to_string();
    });
}
pub fn vc_set_externals(o: Id, e: Vec<(Id, Id)>) {
    for &(k, _) in &e {
        retain(k);
    }
    vc(o, |d| d.externals = e);
}
extern "sysv64" fn vc_init(o: Id, _s: Sel) -> Id {
    send2(o, sel!("initWithNibName:bundle:"), 0, 0)
}
extern "sysv64" fn vc_init_nib(o: Id, _s: Sel, n: Id, _b: Id) -> Id {
    let name = if n == 0 { String::new() } else { nsstr(n) };
    vc_set_nib(o, Path::new(""), &name);
    o
}
/// Nib in the bundle (with its language folders).
fn bundle_nib(name: &str) -> Option<PathBuf> {
    nib_in(0, name)
}
fn nib_in(bundle: Id, name: &str) -> Option<PathBuf> {
    let r = foundation::resources_of(bundle);
    let mut dirs = vec![r.clone(), r.join("Base.lproj"), r.join("en.lproj"), r.join("English.lproj")];
    if let Ok(e) = std::fs::read_dir(&r) {
        dirs.extend(e.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "lproj")));
    }
    dirs.iter().find_map(|d| nib::nib_file(d, name))
}
extern "sysv64" fn vc_load_view(o: Id, _s: Sel) {
    let (dir, mut name, ext) = vc(o, |d| (d.dir.clone(), d.nib.clone(), d.externals.clone()));
    if name.is_empty() {
        // AppKit falls back to a nib named like the class
        name = class_name(class_of(o)).rsplit(['.', '$']).next().unwrap_or_default().to_string();
    }
    let file = if dir.as_os_str().is_empty() { None } else { nib::nib_file(&dir, &name) }.or_else(|| bundle_nib(&name));
    let ok = file.map(|f| {
        let ext: Vec<(String, Id)> = ext.iter().map(|&(k, v)| (nsstr(k), v)).collect();
        nib::load(&f, o, &ext, get(o, "storyboard"), &table_of(&dir, &name))
    });
    match ok {
        Some(Err(e)) => fatal(&e),
        _ if vc(o, |d| d.view) != 0 => {}
        _ => {
            let v = send_id_rect(send0(host_class("NSView"), sel!("alloc")), sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: 480.0, h: 270.0 });
            vc(o, |d| d.view = v);
        }
    }
}
/// Name of the string table of a storyboard (`Main.storyboardc` → `Main`) or nib.
fn table_of(dir: &Path, nib: &str) -> String {
    if dir.extension().is_some_and(|e| e == "storyboardc") {
        return dir.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }
    nib.to_string()
}
extern "sysv64" fn vc_view(o: Id, _s: Sel) -> Id {
    if vc(o, |d| d.view == 0 && !std::mem::replace(&mut d.loading, true)) {
        send0(o, sel!("loadView"));
        let v = vc(o, |d| {
            d.loading = false;
            d.view
        });
        chain::set_owner(v, o);
        super::extra::embed_segues(o);
        send0(o, sel!("viewDidLoad"));
    }
    vc(o, |d| d.view)
}
extern "sysv64" fn vc_set_view(o: Id, _s: Sel, v: Id) {
    retain(v);
    let old = vc(o, |d| std::mem::replace(&mut d.view, v));
    if old != v {
        chain::set_owner(old, 0);
    }
    chain::set_owner(v, o);
    release(old);
}
extern "sysv64" fn vc_loaded(o: Id, _s: Sel) -> i8 {
    (vc(o, |d| d.view) != 0) as i8
}
pub extern "sysv64" fn vc_add_child(o: Id, _s: Sel, c: Id) {
    retain(c);
    let (p, me) = (chain::parent(c), vc(o, |d| d.children.contains(&c)));
    if me {
        return release(c);
    }
    if p != 0 {
        send0(c, sel!("removeFromParentViewController"));
    }
    vc(o, |d| d.children.push(c));
    chain::set_parent(c, o);
}
pub fn vc_drop_child(o: Id, c: Id) {
    let had = vc(o, |d| {
        let n = d.children.len();
        d.children.retain(|x| *x != c);
        n != d.children.len()
    });
    if had {
        ar(c);
    }
}
extern "sysv64" fn vc_children(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&vc(o, |d| d.children.clone())))
}
macro_rules! slot {
    ($get:ident, $set:ident, $key:literal) => {
        extern "sysv64" fn $get(o: Id, _s: Sel) -> Id {
            get(o, $key)
        }
        extern "sysv64" fn $set(o: Id, _s: Sel, v: Id) {
            put(o, $key, v)
        }
    };
}
slot!(get_title, put_title, "title");
slot!(get_storyboard, put_storyboard, "storyboard");
slot!(get_represented, put_represented, "represented");
slot!(get_identifier, put_identifier, "identifier");

/// Appearance callbacks of the content view controller.
pub fn vc_appear(o: Id, on: bool) {
    if o == 0 || vc(o, |d| std::mem::replace(&mut d.appeared, on)) == on {
        return;
    }
    vc_appear(super::extra::shown_tab(o), on);
    if on {
        send0(o, sel!("viewWillAppear"));
        send0(o, sel!("viewDidAppear"));
    } else {
        send0(o, sel!("viewWillDisappear"));
        send0(o, sel!("viewDidDisappear"));
    }
}

// windows ----------------------------------------------------------

/// `-initWithContentRect:styleMask:backing:defer:` (may be overridden by the app).
pub fn w_init_content_msg(o: Id, r: Rect, style: u64) -> Id {
    let s = sel!("initWithContentRect:styleMask:backing:defer:");
    let ir = imp_for(o, s);
    // SAFETY: signature of the designated NSWindow initialiser.
    let f: extern "sysv64" fn(Id, Sel, Rect, u64, u64, u64) -> Id = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, r, style, 2, 0)
}

extern "sysv64" fn w_set_content_vc(o: Id, _s: Sel, c: Id) {
    let old = get(o, "contentVC");
    if old == c {
        return;
    }
    vc_appear(old, false);
    put(o, "contentVC", c);
    let v = send0(c, sel!("view"));
    if v == 0 {
        return;
    }
    let f = vread(v, |d| d.frame);
    if f.w > 0.0 && f.h > 0.0 {
        w_set_content_size(o, 0, Size { w: f.w, h: f.h });
    }
    send1(o, sel!("setContentView:"), v);
    let t = get(c, "title");
    if t != 0 {
        send1(o, sel!("setTitle:"), t);
    }
    super::extra::tab_toolbar(o, c);
    if wread(o, |d| d.visible) {
        vc_appear(c, true);
    }
}
extern "sysv64" fn w_content_vc(o: Id, _s: Sel) -> Id {
    get(o, "contentVC")
}
/// Close, minimise, zoom …: Windows draws its own, the program gets stand-ins.
extern "sysv64" fn w_std_button(o: Id, _s: Sel, kind: usize) -> Id {
    if kind > 8 {
        return 0;
    }
    let key = format!("stdButton{kind}");
    let b = super::super::sysfw::prop(o, &key);
    if b != 0 {
        return b;
    }
    let b = ar(send0(send0(host_class("NSButton"), sel!("alloc")), sel!("init")));
    super::super::sysfw::set_prop(o, &key, b);
    b
}
extern "sysv64" fn w_with_vc(c: usize, _s: Sel, v: Id) -> Id {
    let o = w_init_content_msg(send0(c, sel!("alloc")), Rect { x: 200.0, y: 200.0, w: 480.0, h: 270.0 }, 15);
    w_set_content_vc(o, 0, v);
    ar(o)
}
extern "sysv64" fn wc_set_content_vc(o: Id, _s: Sel, c: Id) {
    let w = send0(o, sel!("window"));
    send1(w, sel!("setContentViewController:"), c);
}
extern "sysv64" fn wc_content_vc(o: Id, _s: Sel) -> Id {
    send0(send0(o, sel!("window")), sel!("contentViewController"))
}
extern "sysv64" fn wc_init_nib(o: Id, _s: Sel, n: Id) -> Id {
    rt(|r| r.payload.insert(o, Payload::WinController { window: 0 }));
    put(o, "nib", n);
    o
}
/// Loads the window of a controller created with a nib name.
pub fn wc_load_nib(o: Id) {
    let n = get(o, "nib");
    if n == 0 {
        return;
    }
    put(o, "nib", 0);
    let name = nsstr(n);
    match bundle_nib(&name).map(|f| nib::load(&f, o, &[], 0, &name)) {
        Some(Ok(_)) => {
            send0(o, sel!("windowDidLoad"));
        }
        Some(Err(e)) => fatal(&e),
        None => fatal(&format!("Die Oberflächendatei „{name}.nib“ fehlt in der App.")),
    }
}

// ---------------------------------------------------------------- NSToolbar

const TOOLBAR_H: f64 = 44.0;

extern "sysv64" fn w_set_toolbar(o: Id, _s: Sel, t: Id) {
    put(o, "toolbar", t);
    let host = if t == 0 {
        0
    } else {
        send_id_rect(send0(host_class("NSView"), sel!("alloc")), sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: 10.0, h: TOOLBAR_H })
    };
    let old = wwrite(o, |d| {
        d.toolbar_h = if t == 0 { 0.0 } else { TOOLBAR_H };
        std::mem::replace(&mut d.toolbar_view, host)
    });
    if old != 0 {
        detach_tree(old);
        release(old);
    }
    for it in foundation::array_items(get(t, "items")) {
        let mut v = get(it, "view");
        if v == 0 {
            let id = nsstr(get(it, "identifier"));
            if id.contains("Space") || id.contains("Separator") {
                continue;
            }
            v = send3(host_class("NSButton"), sel!("buttonWithTitle:target:action:"), get(it, "label"), 0, 0);
            let (tg, a) = any(it, |x: &mut (Id, Sel)| *x).unwrap_or_default();
            vwrite(v, |d| {
                d.target = tg;
                d.action = a;
            });
            put(it, "view", v);
        }
        // an item shows its picture on the button that stands for it
        let img = get(it, "image");
        if img != 0 && vread(v, |d| d.kind == Kind::Button) && send0(v, sel!("image")) == 0 {
            send1(v, sel!("setImage:"), img);
        }
        add_subview(host, v);
    }
    place_window(o);
    if host != 0 {
        attach_tree(host, o);
    }
    toolbar_layout(o);
    relayout(o);
}
/// Distributes the toolbar items (flexible spaces share the rest).
pub fn toolbar_layout(w: Id) {
    let (host, width) = wread(w, |d| (d.toolbar_view, d.frame.w));
    if host == 0 {
        return;
    }
    vwrite(host, |d| d.frame = Rect { x: 0.0, y: 0.0, w: width, h: TOOLBAR_H });
    let items = foundation::array_items(get(get(w, "toolbar"), "items"));
    for &it in &items {
        let v = get(it, "view");
        if v != 0 && vread(v, |d| d.frame.w < 1.0 || d.frame.h < 1.0) {
            let f = vread(v, |d| d.frame);
            send0(v, sel!("sizeToFit"));
            let z = vread(v, |d| d.frame);
            if z.w < 1.0 || z.h < 1.0 {
                set_view_frame(v, Rect { w: if z.w < 1.0 { 32.0 } else { z.w }, h: if z.h < 1.0 { 24.0 } else { z.h }, ..f });
            }
        }
    }
    let cell = |it: Id| -> (f64, bool) {
        let id = nsstr(get(it, "identifier"));
        match get(it, "view") {
            0 if id.contains("Flexible") => (0.0, true),
            0 => (24.0, false),
            v => (vread(v, |d| d.frame.w), false),
        }
    };
    let cells: Vec<(Id, f64, bool)> = items.into_iter().map(|i| (i, cell(i))).map(|(i, (w, f))| (i, w, f)).collect();
    let used: f64 = cells.iter().map(|c| c.1 + 8.0).sum();
    let flex = cells.iter().filter(|c| c.2).count();
    let share = if flex > 0 { ((width - used) / flex as f64).max(0.0) } else { 0.0 };
    let mut x = 8.0;
    for (it, cw, f) in cells {
        let v = get(it, "view");
        if v != 0 {
            vwrite(v, |d| {
                d.frame.x = x;
                d.frame.y = (TOOLBAR_H - d.frame.h) / 2.0;
            });
        }
        x += 8.0 + if f { share } else { cw };
    }
}
extern "sysv64" fn tb_init(o: Id, _s: Sel, id: Id) -> Id {
    put(o, "identifier", id);
    o
}
extern "sysv64" fn tb_set_delegate(o: Id, _s: Sel, d: Id) {
    // toolbars filled by code: ask the delegate for the default items
    if d == 0 || !responds(d, sel!("toolbarDefaultItemIdentifiers:")) || get(o, "items") != 0 {
        return;
    }
    let mut v = Vec::new();
    for id in foundation::array_items(send1(d, sel!("toolbarDefaultItemIdentifiers:"), o)) {
        let name = nsstr(id);
        let it = if name.starts_with("NSToolbar") || !responds(d, sel!("toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:")) {
            ar(tb_init(create_instance(host_class("NSToolbarItem"), 0), 0, id))
        } else {
            send3(d, sel!("toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:"), o, id, 1)
        };
        if it != 0 {
            v.push(it);
        }
    }
    put(o, "items", ar(foundation::new_array(&v)));
}
slot!(ti_label, ti_set_label, "label");
slot!(ti_view, ti_set_view, "view");
slot!(ti_image, ti_set_image, "image");
pub extern "sysv64" fn ti_target(o: Id, _s: Sel) -> Id {
    any(o, |x: &mut (Id, Sel)| x.0).unwrap_or(0)
}
pub extern "sysv64" fn ti_action(o: Id, _s: Sel) -> Sel {
    any(o, |x: &mut (Id, Sel)| x.1).unwrap_or(0)
}
extern "sysv64" fn ti_set_target(o: Id, _s: Sel, t: Id) {
    let a = any(o, |x: &mut (Id, Sel)| x.1).unwrap_or(0);
    set_any(o, (t, a));
}
extern "sysv64" fn ti_set_action(o: Id, _s: Sel, a: Sel) {
    let t = any(o, |x: &mut (Id, Sel)| x.0).unwrap_or(0);
    set_any(o, (t, a));
}

// ---------------------------------------------------------------- NSStoryboard / NSNib

extern "sysv64" fn sb_named(_c: usize, _s: Sel, n: Id, _b: Id) -> Id {
    storyboard(&nsstr(n)).unwrap_or_else(|| fatal(&format!("Das Storyboard „{}“ fehlt in der App.", nsstr(n))))
}
fn storyboard(name: &str) -> Option<Id> {
    let r = resources_dir();
    let file = format!("{}.storyboardc", name.trim_end_matches(".storyboard"));
    let dir = [r.clone(), r.join("Base.lproj"), r.join("en.lproj")].into_iter().map(|d| d.join(&file)).find(|d| d.is_dir())?;
    let info = plist::Value::from_file(dir.join("Info.plist")).ok()?.into_dictionary()?;
    let o = create_instance(host_class("NSStoryboard"), 0);
    set_any(o, (dir, info));
    Some(ar(o))
}
fn instantiate(sb: Id, nib_name: &str, show_errors: bool) -> Id {
    let Some(dir) = any(sb, |d: &mut (PathBuf, plist::Dictionary)| d.0.clone()) else { return 0 };
    let Some(f) = nib::nib_file(&dir, nib_name) else {
        if show_errors {
            fatal(&format!("Die Szene „{nib_name}“ fehlt im Storyboard."));
        }
        return 0;
    };
    let owner = ar(create_instance(host_class("NSObject"), 0));
    retain(sb);
    let scene = match nib::load(&f, owner, &[], sb, &table_of(&dir, "")) {
        Ok(l) => l.scene,
        Err(e) => fatal(&e),
    };
    if is_kind(scene, "NSWindowController") {
        send0(scene, sel!("windowDidLoad"));
    }
    scene
}
extern "sysv64" fn sb_controller(o: Id, _s: Sel, id: Id) -> Id {
    let id = nsstr(id);
    let nib = any(o, |d: &mut (PathBuf, plist::Dictionary)| {
        Some(d.1.get("NSViewControllerIdentifiersToNibNames")?.as_dictionary()?.get(&id)?.as_string()?.to_string())
    })
    .flatten()
    .unwrap_or(id);
    instantiate(o, &nib, true)
}
extern "sysv64" fn sb_initial(o: Id, s: Sel) -> Id {
    let id = any(o, |d: &mut (PathBuf, plist::Dictionary)| {
        ["NSStoryboardDesignatedEntryPointIdentifier", "NSStoryboardEntryPoint"]
            .iter()
            .find_map(|k| Some(d.1.get(k)?.as_string()?.to_string()))
    })
    .flatten();
    id.map_or(0, |i| sb_controller(o, s, str_ar(&i)))
}

/// Loads the main nib or storyboard named in Info.plist. Returns false if there is none.
pub fn load_main_interface() -> Result<bool, String> {
    let me = NSAPP.get();
    if let Some(n) = foundation::info_string("NSMainStoryboardFile") {
        let Some(sb) = storyboard(&n) else { return Err(format!("Das Storyboard „{n}“ fehlt in der App.")) };
        retain(sb);
        app(|a| a.main_storyboard = sb);
        let menu = any(sb, |d: &mut (PathBuf, plist::Dictionary)| d.1.get("NSStoryboardMainMenu").and_then(|m| Some(m.as_string()?.to_string()))).flatten();
        if let Some(m) = menu {
            instantiate(sb, &m, false);
        }
        let c = sb_initial(sb, 0);
        if c != 0 {
            if is_kind(c, "NSWindowController") {
                send1(c, sel!("showWindow:"), 0);
            } else {
                let w = retain(w_with_vc(host_class("NSWindow"), 0, c));
                show_window(w, true);
            }
        }
        return Ok(true);
    }
    if let Some(n) = foundation::info_string("NSMainNibFile") {
        let Some(f) = bundle_nib(&n) else { return Err(format!("Die Oberflächendatei „{n}.nib“ fehlt in der App.")) };
        let l = nib::load(&f, me, &[], 0, &n)?;
        for w in l.windows {
            show_window(w, true);
        }
        return Ok(true);
    }
    Ok(false)
}
extern "sysv64" fn sb_main(_c: usize, _s: Sel) -> Id {
    app(|a| a.main_storyboard)
}
extern "sysv64" fn bu_load_nib(o: Id, _s: Sel, n: Id, owner: Id, out: *mut Id) -> i8 {
    let name = nsstr(n);
    let Some(f) = nib_in(o, &name) else { return 0 };
    match nib::load(&f, owner, &[], 0, &name) {
        Ok(l) => {
            for &w in &l.windows {
                show_window(w, true);
            }
            if !out.is_null() {
                // SAFETY: optional guest out-pointer.
                unsafe { *out = ar(foundation::new_array(&l.windows)) };
            }
            1
        }
        Err(e) => fatal(&e),
    }
}

// ---------------------------------------------------------------- NSStatusBar (tray)

struct Status {
    item: Id,
    button: Id,
    uid: u32,
    length: f64,
    visible: bool,
    shown: bool,
    icon: usize,
    mask: u64,
}
static STATUS: Mutex<Vec<Status>> = Mutex::new(Vec::new());
static TRAY: AtomicUsize = AtomicUsize::new(0);
const WM_TRAY: u32 = 0x8000 + 41;

fn status<R: Default>(item: Id, f: impl FnOnce(&mut Status) -> R) -> R {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|s| s.item == item || s.button == item).map(f).unwrap_or_default()
}
pub fn reset() {
    super::extra::reset();
    LAST_POPUP.store(0, Ordering::SeqCst);
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    TRAY.store(0, Ordering::SeqCst);
    CATALOGS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    HANDLERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
/// Removes our tray icons (program end).
pub fn remove_tray() {
    let uids: Vec<(u32, usize)> = {
        let mut g = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        g.drain(..).filter(|s| s.shown).map(|s| (s.uid, s.icon)).collect()
    };
    for (u, icon) in uids {
        notify_icon(2, u, icon, "");
    }
}
pub fn has_tray() -> bool {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|s| s.shown)
}

fn tray_window() -> usize {
    let t = TRAY.load(Ordering::SeqCst);
    if t != 0 {
        return t;
    }
    gui();
    let cls = wide("MachdockNSStatusBar");
    // SAFETY: window class and hidden window owned by this thread.
    let hw = unsafe {
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(tray_proc);
        wc.hInstance = win::hinstance() as _;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        CreateWindowExW(0, cls.as_ptr(), cls.as_ptr(), 0x8000_0000, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), wc.hInstance, std::ptr::null())
    } as usize;
    TRAY.store(hw, Ordering::SeqCst);
    hw
}

fn notify_icon(op: u32, uid: u32, icon: usize, tip: &str) {
    use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NOTIFYICONDATAW, Shell_NotifyIconW};
    if app(|a| a.hidden) {
        return;
    }
    // SAFETY: fully initialised structure for our own tray window.
    unsafe {
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = h(tray_window());
        n.uID = uid;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = icon as _;
        for (d, c) in n.szTip.iter_mut().zip(tip.encode_utf16().take(126)) {
            *d = c;
        }
        Shell_NotifyIconW(op, &n);
    }
}

/// Message bubble in the corner of the screen.
pub fn balloon(title: &str, text: &str) {
    use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_INFO, NIF_TIP, NIM_ADD, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};
    if test_mode() {
        out_line(&format!("[notify] {title}: {text}"));
        return;
    }
    // SAFETY: fully initialised structure for our own tray window; the icon stays until the end.
    unsafe {
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = h(tray_window());
        n.uID = 0xFFFF;
        n.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
        n.hIcon = LoadIconW(std::ptr::null_mut(), IDI_INFORMATION);
        let put = |d: &mut [u16], s: &str| d.iter_mut().rev().skip(1).rev().zip(s.encode_utf16()).for_each(|(d, c)| *d = c);
        put(&mut n.szTip, &foundation::process_name());
        put(&mut n.szInfoTitle, title);
        put(&mut n.szInfo, text);
        if Shell_NotifyIconW(NIM_MODIFY, &n) == 0 {
            Shell_NotifyIconW(NIM_ADD, &n);
        }
    }
}

fn taskbar_is_light() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|v| v != 0)
}

/// Tray icon from the button's image, or from its title.
fn make_icon(img: Id, title: &str, dimmed: bool) -> usize {
    // SAFETY: plain query.
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    icon_from(img, title, dimmed, n)
}
/// Title bar and taskbar show the icon of the app.
pub fn window_icon(hwnd: Hwnd) {
    static ICONS: std::sync::OnceLock<[usize; 2]> = std::sync::OnceLock::new();
    if hwnd == 0 || app(|a| a.hidden) {
        return;
    }
    let icons = *ICONS.get_or_init(|| match image_named("NSApplicationIcon") {
        0 => [0, 0],
        // SAFETY: plain queries.
        i => unsafe { [GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CXICON)] }.map(|n| icon_from(i, "", false, n.max(16))),
    });
    for (k, i) in icons.into_iter().enumerate() {
        if i != 0 {
            // SAFETY: own window; the icons stay for the life of the program.
            unsafe { SendMessageW(h(hwnd), 0x0080, k, i as LPARAM) };
        }
    }
}
fn icon_from(img: Id, title: &str, dimmed: bool, n: i32) -> usize {
    let mut ink = if taskbar_is_light() { [0.0, 0.0, 0.0, 1.0] } else { [1.0; 4] };
    if dimmed {
        ink[3] = 0.45;
    }
    let px = n as usize;
    let mut out = vec![0u8; px * px * 4];
    if img != 0 {
        let sz = image_size(img);
        let m = sz.w.max(sz.h).max(1.0);
        let (w, h) = (((sz.w / m * n as f64).round() as usize).clamp(1, px), ((sz.h / m * n as f64).round() as usize).clamp(1, px));
        let tint = image_is_gray(img).then_some(ink);
        let Some(b) = any(img, |i: &mut ImageData| i.scaled(w, h, tint)).flatten() else { return 0 };
        let (ox, oy) = ((px - w) / 2, (px - h) / 2);
        for y in 0..h {
            let at = ((y + oy) * px + ox) * 4;
            out[at..at + w * 4].copy_from_slice(&b[y * w * 4..(y + 1) * w * 4]);
        }
        // icons want straight alpha
        for p in out.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 {
                for c in &mut p[..3] {
                    *c = (*c as u32 * 255 / a).min(255) as u8;
                }
            }
        }
    }
    // SAFETY: bitmaps created and freed here; the icon copies them.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let Some((bmp, bits)) = dib(dc, n, n) else {
            DeleteDC(dc);
            return 0;
        };
        if img == 0 {
            let old = SelectObject(dc, bmp as HGDIOBJ);
            let mut r = RECT { left: 0, top: 0, right: n, bottom: n };
            let len = title.chars().count().clamp(1, 4) as f64;
            let f = FontSpec { size: (n as f64 * if len > 2.0 { 0.5 } else { 0.8 }).round(), bold: true, mono: false };
            let short: String = title.chars().take(4).collect();
            text_at(dc as usize, &short, &mut r, f, [1.0; 4], DT_CENTER | DT_VCENTER | DT_SINGLELINE, 1.0);
            GdiFlush();
            SelectObject(dc, old);
            let src = std::slice::from_raw_parts(bits, out.len());
            for (o, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
                let a = (s[1] as f64 * ink[3]) as u8;
                *o = [(ink[2] * 255.0) as u8, (ink[1] * 255.0) as u8, (ink[0] * 255.0) as u8, a];
            }
        }
        std::ptr::copy_nonoverlapping(out.as_ptr(), bits, out.len());
        let mask = CreateBitmap(n, n, 1, 1, std::ptr::null());
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: bmp };
        let icon = CreateIconIndirect(&ii) as usize;
        DeleteObject(mask as HGDIOBJ);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        icon
    }
}

/// Image, title or visibility of a status item (or its button) changed.
pub fn status_changed(o: Id) {
    let Some((button, uid, shown, visible, old)) = status(o, |s| Some((s.button, s.uid, s.shown, s.visible && s.length != 0.0, s.icon))) else { return };
    let (img, title, dim, tip) = vread(button, |d| (d.image, d.text.clone(), d.dimmed || !d.enabled, d.tip.clone()));
    let want = visible && (img != 0 || !title.trim().is_empty());
    let icon = if want { make_icon(img, &title, dim) } else { 0 };
    let name = app_name();
    let tip = match (tip.is_empty(), title.trim().is_empty()) {
        (false, _) => tip,
        (_, false) => format!("{name}: {title}"),
        _ => name,
    };
    match (shown, want) {
        (false, true) => notify_icon(0, uid, icon, &tip),
        (true, true) => notify_icon(1, uid, icon, &tip),
        (true, false) => notify_icon(2, uid, icon, &tip),
        _ => {}
    }
    status(o, |s| {
        s.shown = want;
        s.icon = icon;
    });
    if old != 0 {
        // SAFETY: icon created by `make_icon`, no longer in use.
        unsafe { DestroyIcon(old as _) };
    }
}

extern "sysv64" fn sb_system(_c: usize, _s: Sel) -> Id {
    shared("NSStatusBar", || create_instance(host_class("NSStatusBar"), 0))
}
extern "sysv64" fn sb_item(_o: Id, _s: Sel, len: f64) -> Id {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let item = create_instance(host_class("NSStatusItem"), 0);
    let button = send_id_rect(send0(host_class("NSStatusBarButton"), sel!("alloc")), sel!("initWithFrame:"), Rect { x: 0.0, y: 0.0, w: 22.0, h: 22.0 });
    vwrite(button, |d| d.bordered = false);
    let uid = NEXT.fetch_add(1, Ordering::SeqCst) as u32;
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).push(Status { item, button, uid, length: len, visible: true, shown: false, icon: 0, mask: 1 << 2 });
    // the status bar keeps its items
    retain(item);
    ar(item)
}
extern "sysv64" fn sb_remove(_o: Id, _s: Sel, item: Id) {
    status(item, |s| s.visible = false);
    status_changed(item);
    let n = {
        let mut g = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        let n = g.len();
        g.retain(|s| s.item != item);
        n - g.len()
    };
    if n > 0 {
        release(item);
    }
}
extern "sysv64" fn sb_thickness(_o: Id, _s: Sel) -> f64 {
    22.0
}
extern "sysv64" fn si_button(o: Id, _s: Sel) -> Id {
    status(o, |s| s.button)
}
extern "sysv64" fn si_length(o: Id, _s: Sel) -> f64 {
    status(o, |s| s.length)
}
extern "sysv64" fn si_set_length(o: Id, _s: Sel, l: f64) {
    let toggled = status(o, |s| (std::mem::replace(&mut s.length, l) == 0.0) != (l == 0.0));
    if toggled {
        status_changed(o);
    }
}
extern "sysv64" fn si_visible(o: Id, _s: Sel) -> i8 {
    status(o, |s| s.visible) as i8
}
extern "sysv64" fn si_set_visible(o: Id, _s: Sel, b: u64) {
    status(o, |s| s.visible = b & 0xFF != 0);
    status_changed(o);
}
extern "sysv64" fn si_bar(_o: Id, s: Sel) -> Id {
    sb_system(0, s)
}
extern "sysv64" fn si_popup(o: Id, _s: Sel, m: Id) {
    popup(m, status(o, |s| s.button));
}
/// Old NSStatusItem API: the item passes these on to its button.
extern "sysv64" fn si_set_image(o: Id, s: Sel, i: Id) {
    v_set_image(si_button(o, s), s, i)
}
extern "sysv64" fn si_set_title(o: Id, s: Sel, t: Id) {
    send1(si_button(o, s), sel!("setTitle:"), t);
}
extern "sysv64" fn si_set_target(o: Id, s: Sel, t: Id) {
    send1(si_button(o, s), sel!("setTarget:"), t);
}
extern "sysv64" fn si_set_action(o: Id, s: Sel, a: Sel) {
    send1(si_button(o, s), sel!("setAction:"), a);
}
extern "sysv64" fn si_set_tip(o: Id, s: Sel, t: Id) {
    v_set_tip(si_button(o, s), s, t)
}
slot!(si_menu, si_set_menu, "menu");

extern "sysv64" fn c_send_on(o: Id, _s: Sel, mask: u64) -> u64 {
    status(o, |s| std::mem::replace(&mut s.mask, mask))
}
extern "sysv64" fn b_set_dimmed(o: Id, _s: Sel, b: u64) {
    vwrite(o, |d| d.dimmed = b & 0xFF != 0);
    status_changed(o);
}
extern "sysv64" fn b_dimmed(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.dimmed) as i8
}
extern "sysv64" fn v_set_tip(o: Id, _s: Sel, t: Id) {
    let t = if t == 0 { String::new() } else { nsstr(t) };
    vwrite(o, |d| d.tip = t);
    status_changed(o);
}

static LAST_POPUP: AtomicUsize = AtomicUsize::new(0);
pub fn last_popup() -> Id {
    LAST_POPUP.load(Ordering::SeqCst)
}

/// Shows a menu at the mouse pointer and performs the chosen entry.
pub fn popup(menu: Id, sender: Id) {
    if menu == 0 {
        return;
    }
    let del = get(menu, "delegate");
    for s in [sel!("menuNeedsUpdate:"), sel!("menuWillOpen:")] {
        if responds(del, s) {
            send1(del, s, menu);
        }
    }
    LAST_POPUP.store(menu, Ordering::SeqCst);
    if app(|a| a.hidden) {
        let t: Vec<String> = mread(menu, |m| m.items.clone()).into_iter().filter(|&i| !iread(i, |d| d.hidden)).map(|i| iread(i, |d| if d.separator { "---".into() } else { d.title.clone() })).collect();
        out_line(&format!("[menu] {}", t.join(" | ")));
        return;
    }
    let mut acc = Vec::new();
    let hm = popup_menu(menu, &mut acc, 1);
    let owner = tray_window();
    // SAFETY: our own menu and window; `TrackPopupMenu` returns the command id.
    let cmd = unsafe {
        let mut p: POINT = std::mem::zeroed();
        GetCursorPos(&mut p);
        SetForegroundWindow(h(owner));
        let c = TrackPopupMenu(hm as HMENU, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, h(owner), std::ptr::null());
        PostMessageW(h(owner), 0, 0, 0);
        DestroyMenu(hm as HMENU);
        c
    };
    if responds(del, sel!("menuDidClose:")) {
        send1(del, sel!("menuDidClose:"), menu);
    }
    let _ = sender;
    if cmd != 0
        && let Some(i) = app(|a| a.cmds.get(&(cmd as u16)).copied())
    {
        perform_item(i);
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TRAY {
        let (left, right) = (lp as u32 == win::WM_LBUTTONUP, lp as u32 == 0x0205);
        if left || right {
            let token = pool_push();
            tray_click(wp as u32, right);
            pool_pop(token);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn tray_click(uid: u32, right: bool) {
    let hit = STATUS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|s| s.uid == uid).map(|s| (s.item, s.button, s.mask));
    let Some((item, button, mask)) = hit else { return };
    let menu = match get(item, "menu") {
        0 => vread(button, |d| d.menu),
        m => m,
    };
    let (target, action) = vread(button, |d| (d.target, d.action));
    let kind = match (right, mask) {
        (false, m) if m & 2 != 0 && m & 4 == 0 => 1,
        (false, _) => 2,
        (true, m) if m & 16 != 0 => 4,
        (true, m) if m & 8 != 0 => 3,
        _ => 0,
    };
    if menu != 0 && (action == 0 || kind == 0) {
        let kind = if right { 3 } else { 1 };
        set_event(EventData { kind, clicks: 1, mods: key_mods(), ..Default::default() });
        return popup(menu, button);
    }
    if kind != 0 && action != 0 {
        set_event(EventData { loc: Point::default(), kind, clicks: 1, mods: key_mods(), window: 0, code: 0, ch: 0, ..Default::default() });
        send_action(action, target, button);
        return;
    }
    if right {
        // every Mac app can be quit from the menu bar or the Dock; offer the same here
        let m = send0(send0(host_class("NSMenu"), sel!("alloc")), sel!("init"));
        let i = send3(m, sel!("addItemWithTitle:action:keyEquivalent:"), str_ar(&format!("{} beenden", app_name())), sel!("terminate:"), str_ar(""));
        send1(i, sel!("setTarget:"), NSAPP.get());
        popup(m, button);
        release(m);
    }
}

// ---------------------------------------------------------------- events

/// Makes `e` the current event of the application.
pub fn set_event(e: EventData) -> Id {
    let o = create_instance(host_class("NSEvent"), 0);
    rt(|r| r.payload.insert(o, Payload::Event(e)));
    let old = app(|a| std::mem::replace(&mut a.current_event, o));
    release(old);
    o
}
extern "sysv64" fn a_current_event(_o: Id, _s: Sel) -> Id {
    app(|a| a.current_event)
}
extern "sysv64" fn ev_code(o: Id, _s: Sel) -> u16 {
    event(o).code
}
extern "sysv64" fn ev_chars(o: Id, _s: Sel) -> Id {
    str_ar(&char::from_u32(event(o).ch).filter(|&c| c != '\0').map(String::from).unwrap_or_default())
}
extern "sysv64" fn ev_cls_mods(_c: usize, _s: Sel) -> u64 {
    key_mods()
}

/// (Windows virtual key, macOS key code)
pub const KEYS: &[(u16, u16)] = &[
    (0x41, 0), (0x53, 1), (0x44, 2), (0x46, 3), (0x48, 4), (0x47, 5), (0x5A, 6), (0x58, 7), (0x43, 8), (0x56, 9), (0x42, 11), (0x51, 12),
    (0x57, 13), (0x45, 14), (0x52, 15), (0x59, 16), (0x54, 17), (0x31, 18), (0x32, 19), (0x33, 20), (0x34, 21), (0x36, 22), (0x35, 23),
    (0xBB, 24), (0x39, 25), (0x37, 26), (0xBD, 27), (0x38, 28), (0x30, 29), (0x4F, 31), (0x55, 32), (0x49, 34), (0x50, 35), (0x0D, 36),
    (0x4C, 37), (0x4A, 38), (0x4B, 40), (0xBC, 43), (0x4E, 45), (0x4D, 46), (0xBE, 47), (0x09, 48), (0x20, 49), (0x08, 51), (0x1B, 53),
    (0x74, 96), (0x75, 97), (0x76, 98), (0x72, 99), (0x77, 100), (0x78, 101), (0x7A, 103), (0x79, 109), (0x7B, 111), (0x24, 115),
    (0x21, 116), (0x2E, 117), (0x73, 118), (0x23, 119), (0x71, 120), (0x22, 121), (0x70, 122), (0x25, 123), (0x27, 124), (0x28, 125), (0x26, 126),
];

/// Keyboard message for guest code that handles keys itself. True if it was handled.
pub fn key_message(msg: &MSG) -> bool {
    let vk = msg.wParam as u16;
    let modifier = matches!(vk, 0x10..=0x12 | 0x5B | 0x5C);
    let (kind, s) = match msg.message {
        0x0100 | 0x0104 if !modifier => (10, sel!("keyDown:")),
        0x0101 | 0x0105 if !modifier => (11, sel!("keyUp:")),
        0x0100 | 0x0101 | 0x0104 | 0x0105 => (12, sel!("flagsChanged:")),
        _ => return false,
    };
    // SAFETY: plain queries about the message's window.
    let (top, ch) = unsafe { (GetAncestor(msg.hwnd, GA_ROOT) as usize, MapVirtualKeyW(vk as u32, 2) & 0x7FFF_FFFF) };
    let Some(w) = app(|a| a.wins.get(&top).copied()) else { return false };
    let focus = app(|a| a.ctl.get(&(msg.hwnd as usize)).copied()).unwrap_or(0);
    if kind == 10 {
        let repeat = msg.lParam & (1 << 30) != 0;
        if super::swiftui::key_down(w, focus, vk, ch, repeat) {
            return true;
        }
    }
    if focus != 0 && vread(focus, |d| d.kind == Kind::TextField && is_edit(d) || d.kind == Kind::Text) {
        return false;
    }
    if focus != 0 && vread(focus, |d| d.kind == Kind::TextView) {
        return kind == 10 && super::extra::textview::key(focus, vk);
    }
    let mut chain = Vec::new();
    let mut v = match app(|a| a.responder) {
        0 => focus,
        r => r,
    };
    while v != 0 && is_view(v) && chain.len() < 100 {
        chain.push(v);
        v = vread(v, |d| d.superview);
    }
    if v != 0 {
        chain.push(v);
    }
    chain.extend([get(w, "contentVC"), w, wread(w, |d| d.controller)]);
    let Some(&to) = chain.iter().find(|&&c| guest_implements(c, s)) else { return false };
    let Some(&(_, code)) = KEYS.iter().find(|k| k.0 == vk).or(modifier.then_some(&(0, 0))) else { return false };
    let ch = char::from_u32(ch).map_or(0, |c| c.to_ascii_lowercase() as u32);
    let e = set_event(EventData { loc: Point::default(), kind, clicks: 0, mods: key_mods(), window: w, code, ch: if modifier { 0 } else { ch }, ..Default::default() });
    send1(to, s, e);
    true
}

// ---------------------------------------------------------------- Carbon hot keys

struct HotKey {
    id: i32,
    sig: [u32; 2],
}
static HOTKEYS: Mutex<Vec<HotKey>> = Mutex::new(Vec::new());
/// (handler, user data)
static HANDLERS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

extern "sysv64" fn hk_register(code: u32, mods: u32, id: u64, _target: usize, _opts: u32, out: *mut usize) -> i32 {
    static NEXT: AtomicUsize = AtomicUsize::new(0x1000);
    let Some(&(vk, _)) = KEYS.iter().find(|k| k.1 as u32 == code) else { return -50 };
    let mut m = 0x4000;
    for (mac, w) in [(0x100, 2), (0x200, 4), (0x800, 1), (0x1000, 2)] {
        if mods & mac != 0 {
            m |= w;
        }
    }
    let n = NEXT.fetch_add(1, Ordering::SeqCst) as i32;
    // SAFETY: thread hot key without a window.
    if !app(|a| a.hidden) && unsafe { RegisterHotKey(std::ptr::null_mut(), n, m, vk as u32) } == 0 {
        return -9878; // eventHotKeyExistsErr
    }
    HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).push(HotKey { id: n, sig: [id as u32, (id >> 32) as u32] });
    if !out.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *out = n as usize };
    }
    0
}
extern "sysv64" fn hk_unregister(r: usize) -> i32 {
    HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| k.id != r as i32);
    // SAFETY: plain call.
    unsafe { UnregisterHotKey(std::ptr::null_mut(), r as i32) };
    0
}
extern "sysv64" fn hk_handler(_t: usize, f: usize, _n: u64, _types: usize, user: usize, out: *mut usize) -> i32 {
    HANDLERS.lock().unwrap_or_else(|e| e.into_inner()).push((f, user));
    if !out.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *out = f };
    }
    0
}
extern "sysv64" fn hk_remove_handler(r: usize) -> i32 {
    HANDLERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|h| h.0 != r);
    0
}
extern "sysv64" fn hk_target() -> usize {
    1
}
#[repr(C)]
struct HotEvent {
    kind: u32,
    sig: [u32; 2],
}
extern "sysv64" fn hk_kind(e: *const HotEvent) -> u32 {
    // SAFETY: event created by `hot_key`.
    if e.is_null() { 0 } else { unsafe { (*e).kind } }
}
extern "sysv64" fn hk_class(_e: usize) -> u32 {
    u32::from_be_bytes(*b"keyb")
}
extern "sysv64" fn hk_param(e: *const HotEvent, _name: u32, _ty: u32, _out_ty: usize, size: u64, out_size: *mut u64, data: *mut [u32; 2]) -> i32 {
    if e.is_null() || size < 8 || data.is_null() {
        return -50;
    }
    // SAFETY: event created by `hot_key`; the guest buffer holds at least 8 bytes.
    unsafe {
        data.write_unaligned((*e).sig);
        if !out_size.is_null() {
            *out_size = 8;
        }
    }
    0
}
extern "sysv64" fn hk_symbolic(out: *mut Id) -> i32 {
    if !out.is_null() {
        // SAFETY: guest out-pointer.
        unsafe { *out = foundation::new_array(&[]) };
    }
    0
}
/// WM_HOTKEY of one of our registrations.
pub fn hot_key(id: i32) {
    let Some(sig) = HOTKEYS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.id == id).map(|k| k.sig) else { return };
    let handlers = HANDLERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for kind in [5, 6] {
        let e = HotEvent { kind, sig };
        for &(f, user) in &handlers {
            // SAFETY: EventHandlerProcPtr `(callRef, event, userData)` installed by the guest.
            let f: extern "sysv64" fn(usize, *const HotEvent, usize) -> i32 = unsafe { std::mem::transmute(f) };
            f(0, &e, user);
        }
    }
}

// ---------------------------------------------------------------- NSCursor, NSWorkspace, login items

fn cursor_id(c: Id) -> u32 {
    any(c, |n: &mut u32| *n).unwrap_or(0)
}
macro_rules! cursors {
    ($($f:ident = $n:expr),*) => { $(
        extern "sysv64" fn $f(_c: usize, _s: Sel) -> Id {
            shared(stringify!($f), || {
                let o = create_instance(host_class("NSCursor"), 0);
                set_any(o, $n as u32);
                o
            })
        }
    )* };
}
cursors!(cur_arrow = 32512, cur_hand = 32649, cur_text = 32513, cur_cross = 32515, cur_we = 32644, cur_ns = 32645, cur_no = 32648);
extern "sysv64" fn cur_set(o: Id, _s: Sel) {
    apply_cursor(cursor_id(o));
}
pub fn apply_cursor(n: u32) {
    if n != 0 {
        // SAFETY: predefined system cursor.
        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), n as usize as *const u16)) };
    }
}

extern "sysv64" fn ws_shared(_c: usize, _s: Sel) -> Id {
    shared("NSWorkspace", || create_instance(host_class("NSWorkspace"), 0))
}
/// Opens web and mail addresses in the user's browser / mail program; nothing else.
extern "sysv64" fn ws_open(_o: Id, _s: Sel, u: Id) -> i8 {
    let t = nsstr(send0(u, sel!("absoluteString")));
    let l = t.to_ascii_lowercase();
    if !["http://", "https://", "mailto:"].iter().any(|p| l.starts_with(p)) || t.chars().any(char::is_control) {
        return 0;
    }
    if test_mode() {
        out_line(&format!("[open] {t}"));
        return 1;
    }
    let (op, w) = (wide("open"), wide(&t));
    // SAFETY: valid strings; the scheme was checked above.
    let r = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), w.as_ptr(), std::ptr::null(), std::ptr::null(), 1)
    };
    (r as isize > 32) as i8
}
extern "sysv64" fn ws_center(_o: Id, _s: Sel) -> Id {
    send0(host_class("NSNotificationCenter"), sel!("defaultCenter"))
}
extern "sysv64" fn ra_current(_c: usize, _s: Sel) -> Id {
    shared("NSRunningApplication", || create_instance(host_class("NSRunningApplication"), 0))
}
extern "sysv64" fn ra_with_id(_c: usize, _s: Sel, id: Id) -> Id {
    let me = foundation::info_string("CFBundleIdentifier").is_some_and(|m| m == nsstr(id));
    let v = if me { vec![ra_current(0, 0)] } else { Vec::new() };
    ar(foundation::new_array(&v))
}

/// "Start at login": an entry in the user's own autostart list.
/// Does the app start with Windows?
pub fn has_login_item() -> bool {
    let name = format!("Machdock {}", foundation::info_string("CFBundleIdentifier").unwrap_or_default());
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .is_ok_and(|k| k.get_raw_value(&name).is_ok())
}
pub extern "sysv64" fn sm_login_item(id: Id, on: u64) -> u8 {
    if test_mode() {
        return 1;
    }
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let name = format!("Machdock {}", foundation::info_string("CFBundleIdentifier").unwrap_or_else(|| nsstr(id)));
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if on & 0xFF == 0 {
        if let Ok(k) = hkcu.open_subkey_with_flags(run, winreg::enums::KEY_READ | winreg::enums::KEY_SET_VALUE)
            && k.get_raw_value(&name).is_ok()
        {
            let _ = k.delete_value(&name);
        }
        return 1;
    }
    let Ok(exe) = std::env::current_exe() else { return 0 };
    let cmd = format!("\"{}\" --run \"{}\"", exe.display(), foundation::bundle_path().replace('/', "\\"));
    hkcu.create_subkey(run).and_then(|(k, _)| k.set_value(&name, &cmd)).is_ok() as u8
}

extern "sysv64" fn dn_center(_c: usize, s: Sel) -> Id {
    let _ = s;
    shared("NSDistributedNotificationCenter", || create_instance(host_class("NSDistributedNotificationCenter"), 0))
}

// ---------------------------------------------------------------- block timers

extern "sysv64" fn tm_block(c: usize, _s: Sel, interval: f64, repeats: u64, block: usize) -> Id {
    let t = tm_block_plain(c, 0, interval, repeats, block);
    schedule_timer(t);
    t
}
extern "sysv64" fn tm_block_plain(c: usize, _s: Sel, interval: f64, repeats: u64, block: usize) -> Id {
    let b = crate::macrt::shims::darwin::s_block_copy(block as _) as usize;
    let t = new_timer(c, interval, 0, 0, 0, repeats & 0xFF != 0, false);
    timer_data(t, |d| d.block = b);
    ar(t)
}
extern "sysv64" fn tm_set_tolerance(_o: Id, _s: Sel, _t: f64) {}

// ---------------------------------------------------------------- tables

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($n:literal => $f:expr),* $(,)?) => {
            match name { $($n => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "wm_image_object" => wm_image_object,
        "RegisterEventHotKey" => hk_register,
        "UnregisterEventHotKey" => hk_unregister,
        "InstallEventHandler" => hk_handler,
        "RemoveEventHandler" => hk_remove_handler,
        "GetEventDispatcherTarget" => hk_target,
        "GetApplicationEventTarget" => hk_target,
        "GetEventMonitorTarget" => hk_target,
        "GetEventKind" => hk_kind,
        "GetEventClass" => hk_class,
        "GetEventParameter" => hk_param,
        "CopySymbolicHotKeys" => hk_symbolic,
        "SMLoginItemSetEnabled" => sm_login_item,
    }
}

/// Adds methods to a host class, creating it if needed.
pub fn add(defs: &mut Vec<ClassDef>, name: &'static str, sup: &'static str, c: &[(&'static str, usize)], i: &[(&'static str, usize)]) {
    let at = match defs.iter().position(|d| d.name == name) {
        Some(i) => i,
        None => {
            defs.push(ClassDef::new(name, Some(sup)));
            defs.len() - 1
        }
    };
    defs[at].cmethods.extend_from_slice(c);
    defs[at].imethods.extend_from_slice(i);
}
pub fn extend(defs: &mut Vec<ClassDef>) {
    super::extra::extend(defs);
    super::swiftui::extend(defs);
    super::quartz::extend(defs);
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {{
            let at = match defs.iter().position(|d| d.name == $name) {
                Some(i) => i,
                None => { defs.push(ClassDef::new($name, Some($sup))); defs.len() - 1 }
            };
            let _ = at;
            $(defs[at].cmethods.push(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize)));)*
            $(defs[at].imethods.push(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize)));)*
        }};
    }
    cls!("NSObject": "", class {} inst { "awakeFromNib" => zero, "prepareForInterfaceBuilder" => zero });
    cls!("NSCoder": "NSObject", class {} inst { "allowsKeyedCoding" => yes, "decodeObjectForKey:" => zero, "containsValueForKey:" => zero, "decodeBoolForKey:" => zero, "decodeIntegerForKey:" => zero });
    cls!("NSKeyedUnarchiver": "NSCoder", class {} inst {});
    cls!("NSImage": "NSObject", class { "wmImageInBundle:name:" => im_in_bundle, "imageNamed:" => im_named, "imageWithSystemSymbolName:accessibilityDescription:" => im_symbol } inst {
        "initWithContentsOfFile:" => im_init_file, "initByReferencingFile:" => im_init_file, "initWithContentsOfURL:" => im_init_url,
        "initWithData:" => im_init_data, "initWithSize:" => im_init_size, "initCopying:" => im_init_copy, "size" => im_size, "setSize:" => im_set_size,
        "setTemplate:" => im_set_template, "isTemplate" => im_template, "name" => im_name, "isValid" => yes, "drawInRect:" => im_draw,
        "drawInRect:fromRect:operation:fraction:" => im_draw_from, "setAccessibilityDescription:" => ignore, "copyWithZone:" => retain_self1,
    });
    cls!("NSResponder": "NSObject", class {} inst { "initWithCoder:" => init_coder, "flagsChanged:" => ignore });
    cls!("NSView": "NSResponder", class {} inst {
        "discardCursorRects" => v_discard_cursors, "resetCursorRects" => zero, "addCursorRect:cursor:" => v_add_cursor,
        "setToolTip:" => v_set_tip, "layout" => zero, "updateLayer" => zero, "wantsLayer" => zero, "layer" => zero,
        "setNeedsLayout:" => ignore, "layoutSubtreeIfNeeded" => zero, "setNeedsUpdateConstraints:" => ignore, "updateConstraints" => zero,
        "addConstraints:" => ignore, "addConstraint:" => ignore, "constraints" => pop_none, "viewDidMoveToWindow" => zero,
        "viewDidMoveToSuperview" => zero, "viewWillMoveToWindow:" => ignore, "setContentHuggingPriority:forOrientation:" => ignore_ff,
        "setContentCompressionResistancePriority:forOrientation:" => ignore_ff, "setIdentifier:" => put_identifier, "identifier" => get_identifier,
        "baselineOffsetFromBottom" => fzero, "setMenu:" => pop_set_menu, "menu" => pop_get_menu,
    });
    cls!("NSControl": "NSView", class {} inst { "sendActionOn:" => c_send_on, "selectedTag" => pop_sel_tag });
    cls!("NSButton": "NSControl", class {} inst {
        "setImage:" => v_set_image, "image" => v_image, "setAppearsDisabled:" => b_set_dimmed, "appearsDisabled" => b_dimmed,
        "highlight:" => ignore, "setImagePosition:" => ignore, "setImageScaling:" => ignore, "setAlternateImage:" => ignore,
        "setContentTintColor:" => set_tint, "setTransparent:" => ignore, "setShowsBorderOnlyWhileMouseInside:" => ignore, "isHighlighted" => zero,
    });
    cls!("NSStatusBarButton": "NSButton", class {} inst {});
    cls!("NSImageView": "NSControl", class { "imageViewWithImage:" => iv_with_image } inst {
        "setImage:" => v_set_image, "image" => v_image, "setImageScaling:" => iv_set_scaling, "imageScaling" => iv_scaling,
        "setContentTintColor:" => set_tint, "setImageAlignment:" => ignore, "setImageFrameStyle:" => ignore, "setEditable:" => ignore, "setAnimates:" => ignore,
    });
    cls!("NSBox": "NSView", class {} inst {
        "setFillColor:" => bx_set_fill, "setBoxType:" => bx_set_type, "contentView" => bx_content, "setContentView:" => bx_set_content,
        "setTitle:" => c_set_string_value, "title" => c_string_value, "setBorderType:" => ignore, "setTitlePosition:" => ignore,
        "setCornerRadius:" => ignore_f, "setBorderColor:" => ignore, "setBorderWidth:" => ignore_f, "setTransparent:" => ignore,
    });
    cls!("NSStackView": "NSView", class { "stackViewWithViews:" => sv_with_views } inst {
        "addArrangedSubview:" => sv_add, "removeArrangedSubview:" => ignore, "arrangedSubviews" => v_subviews, "setOrientation:" => sv_set_orientation,
        "setSpacing:" => sv_set_spacing, "setAlignment:" => ignore, "setDistribution:" => ignore,
    });
    cls!("NSPopUpButton": "NSButton", class {} inst {
        "initWithFrame:pullsDown:" => pop_init, "addItemWithTitle:" => pop_add, "addItemsWithTitles:" => pop_add_all, "removeAllItems" => pop_clear,
        "selectItemAtIndex:" => pop_select, "indexOfSelectedItem" => pop_index, "selectedItem" => pop_selected, "titleOfSelectedItem" => pop_title,
        "selectItemWithTitle:" => pop_select_title, "selectItemWithTag:" => pop_select_tag, "selectItem:" => pop_select_item,
        "itemArray" => pop_array, "numberOfItems" => pop_count, "itemAtIndex:" => pop_item_at, "lastItem" => pop_last, "itemTitles" => pop_titles,
        "synchronizeTitleAndSelectedItem" => zero,
    });
    cls!("NSSegmentedControl": "NSControl", class {} inst {
        "selectedSegment" => sg_selected, "indexOfSelectedItem" => sg_selected, "setSelectedSegment:" => sg_select, "segmentCount" => sg_count,
        "setSegmentCount:" => sg_set_count, "setLabel:forSegment:" => sg_set_label, "labelForSegment:" => sg_label, "setWidth:forSegment:" => sg_set_width,
        "setSelected:forSegment:" => sg_set_selected, "isSelectedForSegment:" => sg_is_selected, "setSegmentStyle:" => ignore, "setTrackingMode:" => ignore,
    });
    cls!("NSViewController": "NSResponder", class {} inst {
        "init" => vc_init, "initWithNibName:bundle:" => vc_init_nib, "loadView" => vc_load_view, "view" => vc_view, "setView:" => vc_set_view,
        "isViewLoaded" => vc_loaded, "viewDidLoad" => zero, "viewWillAppear" => zero, "viewDidAppear" => zero, "viewWillDisappear" => zero,
        "viewDidDisappear" => zero, "viewDidLayout" => zero, "viewWillLayout" => zero, "title" => get_title, "setTitle:" => put_title,
        "storyboard" => get_storyboard, "setStoryboard:" => put_storyboard, "representedObject" => get_represented, "setRepresentedObject:" => put_represented,
        "addChildViewController:" => vc_add_child, "childViewControllers" => vc_children, "prepareForSegue:sender:" => ignore,
        "setPreferredContentSize:" => vc_set_pref_size, "identifier" => get_identifier, "setIdentifier:" => put_identifier,
    });
    cls!("NSWindow": "NSResponder", class { "windowWithContentViewController:" => w_with_vc } inst {
        "setContentViewController:" => w_set_content_vc, "contentViewController" => w_content_vc, "setToolbar:" => w_set_toolbar, "toolbar" => get_toolbar,
        "setIdentifier:" => put_identifier, "identifier" => get_identifier, "setShowsToolbarButton:" => ignore, "standardWindowButton:" => w_std_button,
        "setAlphaValue:" => ignore_f, "invalidateShadow" => zero, "layoutIfNeeded" => zero, "setAutorecalculatesKeyViewLoop:" => ignore,
    });
    cls!("NSWindowController": "NSResponder", class {} inst {
        "setContentViewController:" => wc_set_content_vc, "contentViewController" => wc_content_vc, "initWithWindowNibName:" => wc_init_nib,
        "windowWillLoad" => zero, "storyboard" => get_storyboard, "setStoryboard:" => put_storyboard, "setShouldCascadeWindows:" => ignore,
        "setWindowFrameAutosaveName:" => ignore,
    });
    cls!("NSToolbar": "NSObject", class {} inst {
        "initWithIdentifier:" => tb_init, "setDelegate:" => tb_set_delegate, "items" => get_items, "setDisplayMode:" => ignore, "setSizeMode:" => ignore,
        "setAllowsUserCustomization:" => ignore, "setAutosavesConfiguration:" => ignore, "setShowsBaselineSeparator:" => ignore, "identifier" => get_identifier,
    });
    cls!("NSToolbarItem": "NSObject", class {} inst {
        "initWithItemIdentifier:" => tb_init, "itemIdentifier" => get_identifier, "label" => ti_label, "setLabel:" => ti_set_label, "setPaletteLabel:" => ignore,
        "view" => ti_view, "setView:" => ti_set_view, "image" => ti_image, "setImage:" => ti_set_image, "setTarget:" => ti_set_target,
        "setAction:" => ti_set_action, "setToolTip:" => ignore, "setMinSize:" => ignore_size, "setMaxSize:" => ignore_size, "setEnabled:" => ignore,
    });
    cls!("NSStoryboard": "NSObject", class { "storyboardWithName:bundle:" => sb_named, "mainStoryboard" => sb_main } inst {
        "instantiateControllerWithIdentifier:" => sb_controller, "instantiateInitialController" => sb_initial,
    });
    cls!("NSBundle": "NSObject", class {} inst { "loadNibNamed:owner:topLevelObjects:" => bu_load_nib, "imageForResource:" => bu_image });
    cls!("NSStatusBar": "NSObject", class { "systemStatusBar" => sb_system } inst {
        "statusItemWithLength:" => sb_item, "removeStatusItem:" => sb_remove, "thickness" => sb_thickness, "isVertical" => zero,
    });
    cls!("NSStatusItem": "NSObject", class {} inst {
        "button" => si_button, "length" => si_length, "setLength:" => si_set_length, "isVisible" => si_visible, "setVisible:" => si_set_visible,
        "statusBar" => si_bar, "menu" => si_menu, "setMenu:" => si_set_menu, "setAutosaveName:" => put_identifier, "autosaveName" => get_identifier,
        "setBehavior:" => ignore, "setHighlightMode:" => ignore, "popUpStatusItemMenu:" => si_popup, "setImage:" => si_set_image, "setTitle:" => si_set_title,
        "setTarget:" => si_set_target, "setAction:" => si_set_action, "setToolTip:" => si_set_tip, "setEnabled:" => ignore, "setAlternateImage:" => ignore,
    });
    cls!("NSApplication": "NSResponder", class {} inst { "currentEvent" => a_current_event, "setPresentationOptions:" => ignore, "deactivate" => zero });
    cls!("NSEvent": "NSObject", class { "modifierFlags" => ev_cls_mods, "addLocalMonitorForEventsMatchingMask:handler:" => zero, "addGlobalMonitorForEventsMatchingMask:handler:" => zero, "removeMonitor:" => ignore } inst {
        "keyCode" => ev_code, "characters" => ev_chars, "charactersIgnoringModifiers" => ev_chars, "isARepeat" => zero, "buttonNumber" => zero,
    });
    cls!("NSMenu": "NSObject", class {} inst { "setDelegate:" => put_delegate, "delegate" => get_delegate, "update" => zero, "indexOfItem:" => mn_index_of, "initWithCoder:" => init_coder });
    cls!("NSMenuItem": "NSObject", class { "sectionHeaderWithTitle:" => mi_section } inst { "initWithCoder:" => init_coder, "keyEquivalentModifierMask" => mi_mods, "isHidden" => mi_is_hidden, "menu" => zero, "setIndentationLevel:" => ignore, "setAttributedTitle:" => ignore, "image" => ti_image, "setImage:" => ti_set_image });
    cls!("NSCursor": "NSObject", class {
        "arrowCursor" => cur_arrow, "pointingHandCursor" => cur_hand, "IBeamCursor" => cur_text, "crosshairCursor" => cur_cross,
        "resizeLeftRightCursor" => cur_we, "resizeUpDownCursor" => cur_ns, "operationNotAllowedCursor" => cur_no,
        "openHandCursor" => cur_hand, "closedHandCursor" => cur_hand, "pop" => zero, "hide" => zero, "unhide" => zero,
    } inst { "set" => cur_set, "push" => cur_set, "pop" => zero });
    cls!("NSWorkspace": "NSObject", class { "sharedWorkspace" => ws_shared } inst {
        "openURL:" => ws_open, "notificationCenter" => ws_center,
    });
    cls!("NSRunningApplication": "NSObject", class { "currentApplication" => ra_current, "runningApplicationsWithBundleIdentifier:" => ra_with_id } inst {
        "isActive" => yes, "activateWithOptions:" => yes, "isTerminated" => zero,
    });
    cls!("NSDistributedNotificationCenter": "NSNotificationCenter", class { "defaultCenter" => dn_center } inst {
        "postNotificationName:object:userInfo:deliverImmediately:" => dn_post, "addObserver:selector:name:object:suspensionBehavior:" => dn_add,
    });
    cls!("NSTimer": "NSObject", class {
        "scheduledTimerWithTimeInterval:repeats:block:" => tm_block, "timerWithTimeInterval:repeats:block:" => tm_block_plain,
    } inst { "setTolerance:" => tm_set_tolerance });
}

extern "sysv64" fn im_draw_from(o: Id, s: Sel, r: Rect, _from: Rect, op: u64, frac: f64) {
    im_draw_op(o, s, r, op, frac)
}
extern "sysv64" fn pop_none(_o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&[]))
}
extern "sysv64" fn ignore_size(_o: Id, _s: Sel, _z: Size) {}
static PREFERRED: Mutex<Option<HashMap<Id, Size>>> = Mutex::new(None);
extern "sysv64" fn vc_set_pref_size(o: Id, _s: Sel, z: Size) {
    PREFERRED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(o, z);
}
/// The size a view controller asked for, if it did.
pub fn preferred_size(o: Id) -> Option<Size> {
    PREFERRED.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&o).copied().filter(|z| z.w > 0.0 || z.h > 0.0)
}
pub fn forget_preferred(o: Id) {
    if let Some(m) = PREFERRED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&o);
    }
}
extern "sysv64" fn get_toolbar(o: Id, _s: Sel) -> Id {
    get(o, "toolbar")
}
extern "sysv64" fn get_items(o: Id, _s: Sel) -> Id {
    get(o, "items")
}
/// Delegates are not retained by AppKit; the interface keeps them alive here.
extern "sysv64" fn put_delegate(o: Id, _s: Sel, d: Id) {
    put(o, "delegate", d)
}
extern "sysv64" fn get_delegate(o: Id, _s: Sel) -> Id {
    get(o, "delegate")
}
extern "sysv64" fn mn_index_of(o: Id, _s: Sel, it: Id) -> i64 {
    mread(o, |m| m.items.iter().position(|&x| x == it).map(|p| p as i64 + 1)).map_or(-1, |p| p - 1)
}
extern "sysv64" fn mi_mods(o: Id, _s: Sel) -> u64 {
    iread(o, |d| d.mods)
}
extern "sysv64" fn mi_is_hidden(o: Id, _s: Sel) -> i8 {
    iread(o, |d| d.hidden) as i8
}
extern "sysv64" fn dn_post(o: Id, _s: Sel, n: Id, x: Id, info: Id, _now: u64) {
    send3(o, sel!("postNotificationName:object:userInfo:"), n, x, info);
}
extern "sysv64" fn dn_add(o: Id, _s: Sel, obs: Id, a: Sel, n: Id, x: Id, _b: u64) {
    // SAFETY: method with four object arguments of our own notification center.
    let ir = imp_for(o, sel!("addObserver:selector:name:object:"));
    let f: extern "sysv64" fn(Id, Sel, Id, Sel, Id, Id) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, sel!("addObserver:selector:name:object:"), obs, a, n, x)
}

// ---------------------------------------------------------------- NSUserDefaults storage

/// Preferences file of the running app (none in test mode or without a bundle id).
fn defaults_file() -> Option<PathBuf> {
    if test_mode() || cfg!(test) {
        return None;
    }
    let id = foundation::info_string("CFBundleIdentifier")?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) || id.starts_with('.') {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("Machdock").join("Preferences").join(format!("{id}.plist")))
}
pub fn load_defaults(o: Id) {
    let Some(d) = defaults_file().and_then(|f| plist::Value::from_file(f).ok()).and_then(|v| v.into_dictionary()) else { return };
    for (k, v) in &d {
        let v = foundation::plist_to_obj(v);
        if v != 0 {
            foundation::dict_set(o, str_ar(k), v);
        }
    }
}
fn save_defaults(o: Id) {
    let Some(f) = defaults_file() else { return };
    let mut d = plist::Dictionary::new();
    for (k, v) in dict_entries(o) {
        if let Some(v) = found2::to_plist(v) {
            d.insert(nsstr(k), v);
        }
    }
    let tmp = f.with_extension("plist.tmp");
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if plist::Value::Dictionary(d).to_file_binary(&tmp).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}
fn registered() -> Id {
    shared("NSUserDefaults.registered", || send0(host_class("NSMutableDictionary"), sel!("new")))
}
pub fn register_defaults(d: Id) {
    for (k, v) in dict_entries(d) {
        foundation::dict_set(registered(), k, v);
    }
}
/// The registered values; the other domains that are not stored are empty.
pub extern "sysv64" fn ud_volatile(_o: Id, _s: Sel, n: Id) -> Id {
    let c = host_class("NSDictionary");
    if nsstr(n) == "NSRegistrationDomain" { send1(c, sel!("dictionaryWithDictionary:"), registered()) } else { send0(c, sel!("dictionary")) }
}
pub extern "sysv64" fn ud_object(o: Id, _s: Sel, k: Id) -> Id {
    match foundation::dict_get(o, k) {
        0 => foundation::dict_get(registered(), k),
        v => v,
    }
}
pub extern "sysv64" fn ud_set(o: Id, s: Sel, v: Id, k: Id) {
    if v == 0 {
        return ud_remove(o, s, k);
    }
    foundation::dict_set(o, k, v);
    defaults_changed(o);
}
pub extern "sysv64" fn ud_remove(o: Id, _s: Sel, k: Id) {
    foundation::d_remove(o, 0, k);
    defaults_changed(o);
}
fn defaults_changed(o: Id) {
    save_defaults(o);
    kvc::refresh(0);
    notify(0, 0, "NSUserDefaultsDidChangeNotification", o);
}

// ---------------------------------------------------------------- test hooks

pub fn describe_view(v: Id) -> String {
    if !matches!(vread(v, |d| d.kind), Kind::PopUp | Kind::Image | Kind::Box | Kind::Segmented) {
        return super::extra::describe_view(v);
    }
    vread(v, |d| match d.kind {
        Kind::PopUp => format!("popup selected={}", d.selected),
        Kind::Image => format!("image {}", if d.image != 0 { "ja" } else { "leer" }),
        Kind::Box => "box".into(),
        Kind::Segmented => format!("segments {:?} selected={}", d.segments.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), d.selected),
        _ => "view".into(),
    })
}
pub fn dump_status() {
    let items: Vec<(Id, f64, bool)> = STATUS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|s| (s.button, s.length, s.visible)).collect();
    for (b, len, visible) in items {
        let (img, text) = vread(b, |d| (d.image, d.text.clone()));
        let name = any(img, |i: &mut ImageData| i.name.clone()).unwrap_or_default();
        out_line(&format!("status \"{text}\" bild=\"{name}\" länge={len} sichtbar={visible}"));
    }
}
/// Scripted steps: `segment:n`, `select:popup=n`, `tray[:n[r]]`, `key:vk[c]`, `shot:file.png`.
pub fn script(cmd: &str, arg: &str) {
    let of = |k: Kind| -> Vec<Id> { all_views().into_iter().map(|e| e.1).filter(|&v| vread(v, |d| d.kind == k)).collect() };
    match cmd {
        "segment" => {
            let n: usize = arg.parse().unwrap_or(0);
            for v in of(Kind::Segmented).into_iter().take(1) {
                let x = vread(v, |d| segment_ranges(d).get(n).map(|r| (r.0 + r.1) / 2.0));
                segment_click(v, x.unwrap_or(-1.0));
            }
        }
        "select" => {
            let (p, n) = arg.split_once('=').unwrap_or(("0", arg));
            if let Some(&v) = of(Kind::PopUp).get(p.parse::<usize>().unwrap_or(0)) {
                let n = n.parse().unwrap_or(0);
                pop_select(v, 0, n);
                pop_picked(v, n);
            }
        }
        "tray" => {
            let right = arg.ends_with('r');
            let n: usize = arg.trim_end_matches('r').parse().unwrap_or(0);
            let uid = STATUS.lock().unwrap_or_else(|e| e.into_inner()).get(n).map(|s| s.uid);
            if let Some(u) = uid {
                tray_click(u, right);
            }
        }
        "key" => {
            let w = app(|a| a.windows.iter().copied().find(|&w| wread(w, |d| d.visible))).unwrap_or(0);
            let hw = wread(w, |d| d.hwnd);
            // SAFETY: message structure for our own window.
            let mut m: MSG = unsafe { std::mem::zeroed() };
            m.hwnd = h(hw);
            m.message = win::WM_KEYDOWN;
            // `key:75c` = with Ctrl held (only this thread's key state changes)
            let ctrl = arg.ends_with('c');
            m.wParam = arg.trim_end_matches('c').parse().unwrap_or(0);
            let hold = |down: bool| {
                let mut k = [0u8; 256];
                k[0x11] = if down { 0x80 } else { 0 };
                // SAFETY: 256-byte key table.
                unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState(k.as_ptr()) };
            };
            if ctrl {
                hold(true);
            }
            out_line(&format!("[key] {}", key_message(&m)));
            if ctrl {
                hold(false);
            }
        }
        "shot" => {
            // `shot:n=file` takes the n-th visible window
            let (n, arg) = match arg.split_once('=') {
                Some((n, f)) if n.parse::<usize>().is_ok() => (n.parse().unwrap_or(0), f),
                _ => (0usize, arg),
            };
            let w = app(|a| a.windows.clone()).into_iter().filter(|&w| wread(w, |d| d.visible)).nth(n).unwrap_or(0);
            if !shot(wread(w, |d| d.hwnd), Path::new(arg)) {
                out_line("[script] kein Bild");
            }
        }
        _ => {}
    }
}
/// Saves a picture of one of our windows.
fn shot(hw: Hwnd, file: &Path) -> bool {
    if hw == 0 {
        return false;
    }
    // SAFETY: bitmap of the window's size, created and freed here.
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h(hw), &mut r);
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let Some((bmp, bits)) = dib(dc, w, hh) else { return false };
        let old = SelectObject(dc, bmp as HGDIOBJ);
        windows_sys::Win32::Storage::Xps::PrintWindow(h(hw), dc, 2);
        GdiFlush();
        let mut px = std::slice::from_raw_parts(bits, (w * hh * 4) as usize).to_vec();
        // without the invisible sizing borders
        let mut v: RECT = std::mem::zeroed();
        let (mut w, mut hh) = (w, hh);
        if windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(h(hw), 9, &raw mut v as *mut _, 16) == 0 && v.left >= r.left && v.top >= r.top && v.right <= r.right && v.bottom <= r.bottom && v.right > v.left {
            let (vw, vh) = (v.right - v.left, v.bottom - v.top);
            px = (0..vh).flat_map(|y| { let a = (((y + v.top - r.top) * w + v.left - r.left) * 4) as usize; px[a..a + vw as usize * 4].to_vec() }).collect();
            (w, hh) = (vw, vh);
        }
        SelectObject(dc, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        image::save_buffer(file, &px, w as u32, hh as u32, image::ExtendedColorType::Rgba8).is_ok()
    }
}

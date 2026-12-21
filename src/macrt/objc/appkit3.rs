//! Third AppKit part: sliders, steppers, scroll views, tables, text views, tab views,
//! popovers, segues, gestures, simple layout constraints, key-value observing of views,
//! login items, open panels, display links and scroll-wheel event taps.

use super::more::{self, blend, fill_round, repaint, text_at};
use super::*;
use crate::macrt::objc::found2::{any, get, put, set_any, shared};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const ACCENT: [f64; 4] = [0.0, 0.478, 1.0, 1.0];
const INK: [f64; 4] = [0.0, 0.0, 0.0, 0.85];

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
extern "sysv64" fn nothing(_o: Id, _s: Sel, _a: usize, _b: usize) {}
extern "sysv64" fn nothing_f(_o: Id, _s: Sel, _a: f64, _b: f64) {}
extern "sysv64" fn nothing_r(_o: Id, _s: Sel, _a: Rect) {}
extern "sysv64" fn nil(_o: Id, _s: Sel) -> Id {
    0
}
extern "sysv64" fn yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn me(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn empty_array(_o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&[]))
}
fn on(b: u64) -> bool {
    b & 0xFF != 0
}

// ---------------------------------------------------------------- painting

/// Window procedures of the system's buttons and combo boxes, which Machdock only repaints.
static PROCS: [std::sync::atomic::AtomicUsize; 2] = [const { std::sync::atomic::AtomicUsize::new(0) }; 2];

/// Gives a system button or combo box the look of a Mac control; its behaviour stays.
pub fn dress(hw: Hwnd, combo: bool) {
    // SAFETY: our own freshly created control; the old procedure is kept and called.
    unsafe {
        let new = if combo { dressed::<1> as *const () } else { dressed::<0> as *const () };
        let old = SetWindowLongPtrW(h(hw), GWLP_WNDPROC, new as isize);
        PROCS[combo as usize].store(old as usize, Ordering::SeqCst);
    }
}
unsafe extern "system" fn dressed<const N: usize>(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hw = hwnd as usize;
    let old: WNDPROC = std::mem::transmute::<usize, WNDPROC>(PROCS[N].load(Ordering::SeqCst));
    match msg {
        win::WM_PAINT => {
            let v = app(|a| a.ctl.get(&hw).copied()).unwrap_or(0);
            if v != 0 {
                paint_dressed(v, hw, N == 1);
                return 0;
            }
        }
        win::WM_ERASEBKGND => return 1,
        _ => {}
    }
    let r = CallWindowProcW(old, hwnd, msg, wp, lp);
    // these let the control draw itself at once, past WM_PAINT
    let redraws = matches!(msg, 0x00F1 | 0x00F3 | 0x0007 | 0x0008 | 0x000A | 0x000C | 0x0128 | 0x014E | 0x0201 | 0x0202 | 0x0203 | 0x0100 | 0x0101)
        || msg == 0x0200 && wp & 1 != 0
        || N == 1 && matches!(msg, 0x0200 | 0x02A3 | 0x0111);
    if redraws && IsWindow(hwnd) != 0 {
        RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
    }
    r
}

static EDIT_PROC: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Text fields: round thin frame, the line centred in it.
pub fn dress_edit(hw: Hwnd) {
    // SAFETY: as in `dress`.
    unsafe {
        let old = SetWindowLongPtrW(h(hw), GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.store(old as usize, Ordering::SeqCst);
        SetWindowPos(h(hw), std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hw = hwnd as usize;
    let old: WNDPROC = std::mem::transmute::<usize, WNDPROC>(EDIT_PROC.load(Ordering::SeqCst));
    match msg {
        0x0083 if lp != 0 => {
            // WM_NCCALCSIZE
            let r = &mut *(lp as *mut RECT);
            let dc = GetDC(hwnd);
            let f = SendMessageW(hwnd, 0x0031, 0, 0);
            let old = if f != 0 { SelectObject(dc, f as HGDIOBJ) } else { std::ptr::null_mut() };
            let mut tm: TEXTMETRICW = std::mem::zeroed();
            GetTextMetricsW(dc, &mut tm);
            if !old.is_null() {
                SelectObject(dc, old);
            }
            ReleaseDC(hwnd, dc);
            let s = win::scale_of(hw);
            let side = (4.0 * s) as i32;
            let free = (r.bottom - r.top - tm.tmHeight).max(0);
            if r.right - r.left > 2 * side {
                r.left += side;
                r.right -= side;
            }
            r.top += free / 2;
            r.bottom -= free - free / 2;
            return 0;
        }
        0x0085 => {
            paint_edit_frame(hw);
            return 0;
        }
        _ => {}
    }
    let r = CallWindowProcW(old, hwnd, msg, wp, lp);
    if matches!(msg, 0x0007 | 0x0008 | 0x000A) {
        paint_edit_frame(hw);
    }
    if msg == 0x0030 {
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    r
}
fn paint_edit_frame(hw: Hwnd) {
    let v = app(|a| a.ctl.get(&hw).copied()).unwrap_or(0);
    if v == 0 {
        return;
    }
    let (framed, bg) = vread(v, |d| (d.bezeled || d.bordered, d.draws_bg || d.bezeled || d.bordered));
    let back = more::backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    let s = win::scale_of(hw);
    // SAFETY: painting the frame of our own control.
    unsafe {
        let (mut wr, mut cr): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        GetWindowRect(h(hw), &mut wr);
        GetClientRect(h(hw), &mut cr);
        let mut o = POINT { x: 0, y: 0 };
        ClientToScreen(h(hw), &mut o);
        let (w, hh) = (wr.right - wr.left, wr.bottom - wr.top);
        let (x, y) = (o.x - wr.left, o.y - wr.top);
        let dc = GetWindowDC(h(hw));
        if let Some((id, mem)) = quartz::begin(w, hh, s, hh as f64 / s, true) {
            let all = RECT { left: 0, top: 0, right: w, bottom: hh };
            fill_round(mem, all, 0, back, None);
            let focus = GetFocus() == h(hw);
            let line = if focus { blend([0.0, 0.478, 1.0, 0.8], back) } else { blend([0.0, 0.0, 0.0, 0.22], back) };
            if bg {
                fill_round(mem, all, if framed { (10.0 * s) as i32 } else { 0 }, [1.0; 4], framed.then_some(line));
            }
            ExcludeClipRect(dc, x, y, x + cr.right, y + cr.bottom);
            quartz::end(id, |m| {
                BitBlt(dc, 0, 0, w, hh, m as HDC, 0, 0, SRCCOPY);
            });
        }
        ReleaseDC(h(hw), dc);
    }
}

fn paint_dressed(v: Id, hw: Hwnd, combo: bool) {
    let bg = wread(vread(v, |d| d.window), |d| d.bg);
    let s = win::scale_of(hw);
    // SAFETY: double-buffered painting of our own control.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(h(hw), &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(h(hw), &mut rc);
        if let Some((id, mem)) = quartz::begin(rc.right, rc.bottom, s, rc.bottom as f64 / s, true) {
            let under = match bg {
                Some(c) => brush(c) as HBRUSH,
                None => GetSysColorBrush(win::COLOR_BTNFACE),
            };
            FillRect(mem as HDC, &rc, under);
            more::paint_behind(v, mem, s);
            let focus = GetFocus() == h(hw) && SendMessageW(h(hw), 0x0129, 0, 0) & 1 == 0;
            if combo {
                let mut b = vec![0u16; 512];
                let n = GetWindowTextW(h(hw), b.as_mut_ptr(), 512).max(0) as usize;
                combo_look(v, mem, rc, s, &String::from_utf16_lossy(&b[..n]), focus);
            } else {
                let check = SendMessageW(h(hw), win::BM_GETCHECK, 0, 0);
                let down = SendMessageW(h(hw), 0x00F2, 0, 0) & 4 != 0;
                button_look(v, mem, rc, s, check, down, focus);
            }
            quartz::end(id, |dc| {
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, dc as HDC, 0, 0, SRCCOPY);
            });
        }
        EndPaint(h(hw), &ps);
    }
}

const RING: [f64; 4] = [0.0, 0.478, 1.0, 0.45];

fn button_look(v: Id, hdc: usize, r: RECT, s: f64, check: isize, down: bool, focus: bool) {
    let back = more::backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    let Some((ty, bezel, text, font, enabled, key, image, color, bordered, pos)) = vread(v, |d| {
        Some((d.btn_type, d.bezel, d.text.clone(), view_font(d), d.enabled, d.key_equiv == "\r", d.image, d.text_color, d.bordered, d.img_pos))
    }) else {
        return;
    };
    let dim = |c: [f64; 4]| if enabled { c } else { [c[0], c[1], c[2], c[3] * 0.35] };
    let u = |x: f64| (x * s).round() as i32;
    let line = blend([0.0, 0.0, 0.0, 0.22], back);
    let mid = (r.top + r.bottom) / 2;
    if matches!(ty, 3 | 4) {
        let n = u(14.0);
        let b = RECT { left: r.left + u(1.0), top: mid - n / 2, right: r.left + u(1.0) + n, bottom: mid - n / 2 + n };
        let round = if ty == 4 { n } else { u(7.0) };
        if focus {
            let m = u(2.0);
            fill_round(hdc, RECT { left: b.left - m, top: b.top - m, right: b.right + m, bottom: b.bottom + m }, round + 2 * m, blend(RING, back), None);
        }
        let mark = check != 0;
        let mut fill = if mark { blend(dim(ACCENT), back) } else { [1.0; 4] };
        if down {
            fill = blend([0.0, 0.0, 0.0, 0.12], fill);
        }
        fill_round(hdc, b, round, fill, (!mark).then_some(line));
        let (x, y, k) = (b.left as f64, b.top as f64, n as f64 / 14.0);
        let p = |a: f64, c: f64| (x + a * k, y + c * k);
        match (ty, check) {
            (_, 0) => {}
            (4, _) => fill_round(hdc, RECT { left: b.left + u(4.5), top: b.top + u(4.5), right: b.right - u(4.5), bottom: b.bottom - u(4.5) }, n, [1.0; 4], None),
            (_, 2) => quartz::px_line(hdc, &[p(3.8, 7.0), p(10.2, 7.0)], 1.8 * k, [1.0; 4]),
            _ => quartz::px_line(hdc, &[p(3.7, 7.3), p(6.1, 9.9), p(10.4, 4.3)], 1.7 * k, [1.0; 4]),
        }
        let mut t = RECT { left: b.right + u(5.0), ..r };
        let (need, room) = (win::measure(&text, font.size, font.bold, font.mono).0, (t.right - t.left) as f64 / s);
        let font = if need > room && room > 0.0 { FontSpec { size: font.size * (room / need).max(0.8), ..font } } else { font };
        text_at(hdc, &text, &mut t, font, blend(dim(color.unwrap_or(INK)), back), DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS, s);
        return;
    }
    let (w, hh) = (r.right - r.left, r.bottom - r.top);
    // help button: a question mark in a circle
    if bezel == 9 {
        let n = u(20.0).min(w).min(hh);
        let b = RECT { left: r.left + (w - n) / 2, top: r.top + (hh - n) / 2, right: r.left + (w - n) / 2 + n, bottom: r.top + (hh - n) / 2 + n };
        fill_round(hdc, b, n, if down { blend([0.0, 0.0, 0.0, 0.12], [1.0; 4]) } else { [1.0; 4] }, Some(line));
        let mut t = b;
        text_at(hdc, "?", &mut t, FontSpec { size: 13.0, bold: true, mono: false }, blend(dim(INK), [1.0; 4]), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP, s);
        return;
    }
    let on = check != 0 && matches!(ty, 1 | 2 | 6);
    // disclosure triangle
    if bezel == 5 {
        let (cx, cy, k) = (((r.left + r.right) / 2) as f64, mid as f64, 3.5 * s);
        let pts = if on { [(cx - k, cy - k / 2.0), (cx, cy + k / 2.0), (cx + k, cy - k / 2.0)] } else { [(cx - k / 2.0, cy - k), (cx + k / 2.0, cy), (cx - k / 2.0, cy + k)] };
        quartz::px_line(hdc, &pts, 1.8 * s, blend(dim([0.0, 0.0, 0.0, 0.6]), back));
        return;
    }
    let blue = (key || on) && enabled;
    let mut fill = if blue { ACCENT } else { [1.0; 4] };
    if down {
        fill = blend([0.0, 0.0, 0.0, 0.12], fill);
    }
    let m = if focus { u(2.0) } else { 0 };
    let round = u(12.0).min(hh);
    if bordered {
        if focus {
            fill_round(hdc, r, round + 2 * m, blend(RING, back), None);
        }
        fill_round(hdc, RECT { left: r.left + m, top: r.top + m, right: r.right - m, bottom: r.bottom - m }, round, fill, (!blue).then_some(line));
    }
    let ink = blend(dim(if blue { [1.0; 4] } else { color.unwrap_or(INK) }), fill);
    let sz = more::image_size(image);
    let only = pos == 1 || text.is_empty();
    let mut t = r;
    if image != 0 && sz.w > 0.0 && sz.h > 0.0 && pos != 0 || image != 0 && text.is_empty() {
        let fit = ((w as f64 / s - 6.0) / sz.w.max(1.0)).min((hh as f64 / s - 4.0) / sz.h.max(1.0)).min(1.0).max(0.05);
        let (pw, ph) = (u(sz.w * fit), u(sz.h * fit));
        let tint = any(image, |i: &mut more::ImageData| i.template).unwrap_or(false).then_some(ink);
        let x = if only { r.left + (w - pw) / 2 } else { r.left + u(7.0) };
        more::blit(image, hdc, x, mid - ph / 2, pw, ph, tint);
        if only {
            return;
        }
        t.left = x + pw + u(2.0);
    }
    text_at(hdc, &text, &mut t, font, ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE, s);
}

fn combo_look(v: Id, hdc: usize, r: RECT, s: f64, shown: &str, focus: bool) {
    let back = more::backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    let (font, enabled, pulls) = vread(v, |d| (Some(view_font(d)), d.enabled, d.pulls_down));
    let u = |x: f64| (x * s).round() as i32;
    let m = if focus { u(2.0) } else { 0 };
    let round = u(12.0);
    if focus {
        fill_round(hdc, r, round + 2 * m, blend(RING, back), None);
    }
    let b = RECT { left: r.left + m, top: r.top + m, right: r.right - m, bottom: r.bottom - m };
    fill_round(hdc, b, round, [1.0; 4], Some(blend([0.0, 0.0, 0.0, 0.22], back)));
    let n = (r.bottom - r.top - u(6.0)).min(u(17.0));
    let mid = (r.top + r.bottom) / 2;
    let k = RECT { left: r.right - u(3.0) - n, top: mid - n / 2, right: r.right - u(3.0), bottom: mid - n / 2 + n };
    fill_round(hdc, k, u(9.0), if enabled { ACCENT } else { [0.75, 0.75, 0.75, 1.0] }, None);
    let (cx, cy, a) = (((k.left + k.right) as f64) / 2.0, mid as f64, 2.6 * s);
    let up = |y: f64| [(cx - a, y + a / 2.0), (cx, y - a / 2.0), (cx + a, y + a / 2.0)];
    let dn = |y: f64| [(cx - a, y - a / 2.0), (cx, y + a / 2.0), (cx + a, y - a / 2.0)];
    if pulls {
        quartz::px_line(hdc, &dn(cy), 1.5 * s, [1.0; 4]);
    } else {
        quartz::px_line(hdc, &up(cy - 3.0 * s), 1.4 * s, [1.0; 4]);
        quartz::px_line(hdc, &dn(cy + 3.0 * s), 1.4 * s, [1.0; 4]);
    }
    let mut t = RECT { left: r.left + u(8.0), right: k.left - u(3.0), ..r };
    let ink = if enabled { INK } else { [0.0, 0.0, 0.0, 0.3] };
    text_at(hdc, shown, &mut t, font.unwrap_or_default(), blend(ink, [1.0; 4]), DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS, s);
}

/// Paints a slider, stepper, table or scroller into `r` (pixels).
pub fn paint(v: Id, kind: Kind, hdc: usize, r: RECT, s: f64) {
    let back = more::backdrop(v).unwrap_or([0.94, 0.94, 0.94, 1.0]);
    let (num, enabled, ticks, w, hh) = vread(v, |d| (d.num, d.enabled, d.ticks, d.frame.w, d.frame.h));
    let px = |x: f64| r.left + (x * s).round() as i32;
    let py = |y: f64| r.top + (y * s).round() as i32;
    let at = |x: f64, y: f64, w: f64, h: f64| RECT { left: px(x), top: py(y), right: px(x + w), bottom: py(y + h) };
    match kind {
        Kind::Slider => {
            let t = part(num);
            let accent = if enabled { ACCENT } else { blend([0.0, 0.0, 0.0, 0.25], back) };
            let groove = blend([0.0, 0.0, 0.0, 0.14], back);
            if w >= hh {
                let (m, k) = (hh / 2.0, 8.0 + t * (w - 16.0));
                fill_round(hdc, at(2.0, m - 2.0, w - 4.0, 4.0), (4.0 * s) as i32, groove, None);
                fill_round(hdc, at(2.0, m - 2.0, k - 2.0, 4.0), (4.0 * s) as i32, accent, None);
                for i in 0..ticks.clamp(0, 200) {
                    let x = 8.0 + (w - 16.0) * i as f64 / (ticks - 1).max(1) as f64;
                    fill_round(hdc, at(x - 0.5, m + 5.0, 1.0, 3.0), 0, groove, None);
                }
                fill_round(hdc, at(k - 7.0, m - 7.0, 14.0, 14.0), (14.0 * s) as i32, [1.0; 4], Some(blend([0.0, 0.0, 0.0, 0.22], back)));
            } else {
                let (m, k) = (w / 2.0, 8.0 + (1.0 - t) * (hh - 16.0));
                fill_round(hdc, at(m - 2.0, 2.0, 4.0, hh - 4.0), (4.0 * s) as i32, groove, None);
                fill_round(hdc, at(m - 2.0, k, 4.0, hh - k - 2.0), (4.0 * s) as i32, accent, None);
                fill_round(hdc, at(m - 7.0, k - 7.0, 14.0, 14.0), (14.0 * s) as i32, [1.0; 4], Some(blend([0.0, 0.0, 0.0, 0.22], back)));
            }
        }
        Kind::Stepper => {
            let (bw, bh) = (13.0f64.min(w), 22.0f64.min(hh));
            let (x, y) = ((w - bw) / 2.0, (hh - bh) / 2.0);
            let line = blend([0.0, 0.0, 0.0, 0.2], back);
            fill_round(hdc, at(x, y, bw, bh), (10.0 * s) as i32, [1.0; 4], Some(line));
            fill_round(hdc, at(x, hh / 2.0, bw, 1.0), 0, line, None);
            let ink = if enabled { [0.25, 0.25, 0.25, 1.0] } else { line };
            let f = FontSpec { size: 7.0, bold: true, mono: false };
            let mut a = at(x, y, bw, bh / 2.0);
            text_at(hdc, "\u{25B2}", &mut a, f, ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP, s);
            let mut b = at(x, hh / 2.0, bw, bh / 2.0);
            text_at(hdc, "\u{25BC}", &mut b, f, ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP, s);
        }
        Kind::Progress => {
            let m = hh / 2.0;
            fill_round(hdc, at(1.0, m - 3.0, w - 2.0, 6.0), (6.0 * s) as i32, blend([0.0, 0.0, 0.0, 0.1], back), None);
            fill_round(hdc, at(1.0, m - 3.0, (w - 2.0) * part(num), 6.0), (6.0 * s) as i32, ACCENT, None);
        }
        Kind::Scroller => {
            let (top, len) = (num[0].clamp(0.0, 1.0), num[2].clamp(0.05, 1.0));
            if len < 1.0 {
                let k = (hh * len).max(24.0);
                fill_round(hdc, at(w - 9.0, 2.0 + (hh - k - 4.0) * top, 7.0, k), (7.0 * s) as i32, blend([0.0, 0.0, 0.0, 0.35], back), None);
            }
        }
        Kind::Table => {
            if let Some(c) = vread(v, |d| d.fill) {
                fill_round(hdc, r, 0, blend(c, back), None);
            }
            let (sel_, ys, rh, gap) = table(v, |t| (t.sel.clone(), t.ys.clone(), t.heights.clone(), t.gap.1));
            for i in sel_ {
                if let (Some(y), Some(rh)) = (ys.get(i as usize), rh.get(i as usize)) {
                    fill_round(hdc, at(4.0, *y, w - 8.0, rh + gap), (10.0 * s) as i32, blend([0.0, 0.478, 1.0, 0.22], back), None);
                }
            }
        }
        Kind::Header => {
            let t = get(v, "table");
            let mut x = 0.0;
            for c in table(t, |t| t.cols.clone()) {
                let (cw, title, hidden) = col(c, |c| (c.w, c.title.clone(), c.hidden));
                if hidden {
                    continue;
                }
                let mut b = at(x + 6.0, 0.0, cw - 8.0, hh);
                text_at(hdc, &title, &mut b, FontSpec { size: 11.0, bold: false, mono: false }, blend([0.0, 0.0, 0.0, 0.6], back), DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS, s);
                x += cw + table(t, |t| t.gap.0);
            }
            fill_round(hdc, at(0.0, hh - 1.0, w, 1.0), 0, blend([0.0, 0.0, 0.0, 0.12], back), None);
        }
        _ => {}
    }
}
/// Position of the value between minimum and maximum (0…1).
fn part(n: [f64; 4]) -> f64 {
    if n[2] > n[1] { ((n[0] - n[1]) / (n[2] - n[1])).clamp(0.0, 1.0) } else { 0.0 }
}

/// Mouse on one of our painted controls; phase 0 = pressed, 1 = dragged, 2 = released.
pub fn mouse(v: Id, phase: u8, x: f64, y: f64) {
    let (kind, enabled, f, num) = vread(v, |d| (d.kind, d.enabled, d.frame, d.num));
    if enabled {
        match kind {
            Kind::Slider if phase < 2 => {
                let t = if f.w >= f.h { (x - 8.0) / (f.w - 16.0) } else { 1.0 - (y - 8.0) / (f.h - 16.0) };
                set_num(v, num[1] + t.clamp(0.0, 1.0) * (num[2] - num[1]));
                act(v);
            }
            Kind::Stepper if phase == 0 => {
                let step = if num[3] != 0.0 { num[3] } else { 1.0 };
                // binary fractions such as 0.01 add up: round to the step
                let n = (num[0] + if y < f.h / 2.0 { step } else { -step }) / step;
                set_num(v, if (n - n.round()).abs() < 1e-6 { n.round() * step } else { n * step });
                act(v);
            }
            Kind::Scroller if phase < 2 && f.h > 0.0 => {
                let sv = vread(v, |d| d.superview);
                let clip = clip_of(sv);
                let doc = vread(clip, |d| d.subviews.first().copied().unwrap_or(0));
                let len = f.h * num[2];
                let t = ((y - len / 2.0) / (f.h - len).max(1.0)).clamp(0.0, 1.0);
                scroll_to(clip, t * (vread(doc, |d| d.frame.h) - f.h).max(0.0));
            }
            Kind::Table if phase == 0 => table_click(v, x, y),
            _ => {}
        }
    }
    gesture(v, phase, Point { x, y: if vread(v, |d| d.flipped) { y } else { f.h - y } });
}
fn act(v: Id) {
    kvc::control_changed(v);
    let (t, a) = vread(v, |d| (d.target, d.action));
    if a != 0 {
        send_action(a, t, v);
    }
}

// ---------------------------------------------------------------- NSSlider / NSStepper / NSProgressIndicator

fn set_num(v: Id, x: f64) {
    vwrite(v, |d| d.num[0] = if d.num[2] >= d.num[1] { x.clamp(d.num[1], d.num[2]) } else { x });
    repaint(v);
}
extern "sysv64" fn n_f64(o: Id, _s: Sel) -> f64 {
    vread(o, |d| d.num[0])
}
extern "sysv64" fn n_f32(o: Id, _s: Sel) -> f32 {
    vread(o, |d| d.num[0]) as f32
}
extern "sysv64" fn n_int(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.num[0]) as i64
}
extern "sysv64" fn n_str(o: Id, _s: Sel) -> Id {
    str_ar(&fmt_double(vread(o, |d| d.num[0])))
}
extern "sysv64" fn n_obj(o: Id, _s: Sel) -> Id {
    foundation::num_ar(foundation::Num::D(vread(o, |d| d.num[0])))
}
extern "sysv64" fn n_set_f64(o: Id, _s: Sel, x: f64) {
    set_num(o, x)
}
extern "sysv64" fn n_set_f32(o: Id, _s: Sel, x: f32) {
    set_num(o, x as f64)
}
extern "sysv64" fn n_set_int(o: Id, _s: Sel, x: i64) {
    set_num(o, x as f64)
}
extern "sysv64" fn n_set_i32(o: Id, _s: Sel, x: i32) {
    set_num(o, x as f64)
}
extern "sysv64" fn n_set_obj(o: Id, _s: Sel, x: Id) {
    set_num(o, send_f64_0(x, sel!("doubleValue")))
}
macro_rules! numfield {
    ($get:ident, $set:ident, $i:literal) => {
        extern "sysv64" fn $get(o: Id, _s: Sel) -> f64 {
            vread(o, |d| d.num[$i])
        }
        extern "sysv64" fn $set(o: Id, _s: Sel, x: f64) {
            vwrite(o, |d| d.num[$i] = x);
            set_num(o, vread(o, |d| d.num[0]));
        }
    };
}
numfield!(n_min, n_set_min, 1);
numfield!(n_max, n_set_max, 2);
numfield!(n_inc, n_set_inc, 3);
extern "sysv64" fn n_ticks(o: Id, _s: Sel) -> i64 {
    vread(o, |d| d.ticks)
}
extern "sysv64" fn n_set_ticks(o: Id, _s: Sel, n: i64) {
    vwrite(o, |d| d.ticks = n);
    repaint(o);
}
extern "sysv64" fn n_by(o: Id, _s: Sel, x: f64) {
    set_num(o, vread(o, |d| d.num[0]) + x)
}

// ---------------------------------------------------------------- scroll views

static HOLD: AtomicUsize = AtomicUsize::new(0);
/// Layout is put off while many views are added.
pub fn held() -> bool {
    HOLD.load(Ordering::SeqCst) > 0
}
pub fn hold(w: Id, f: impl FnOnce()) {
    HOLD.fetch_add(1, Ordering::SeqCst);
    f();
    HOLD.fetch_sub(1, Ordering::SeqCst);
    if w != 0 {
        relayout(w);
    }
}
fn clip_of(sv: Id) -> Id {
    let holds_header = |c: Id| {
        let doc = doc_of(c);
        doc != 0 && vread(doc, |d| d.kind == Kind::Header)
    };
    vread(sv, |d| d.subviews.clone()).into_iter().find(|&c| vread(c, |d| d.kind == Kind::Clip) && !holds_header(c)).unwrap_or(0)
}
fn doc_of(clip: Id) -> Id {
    vread(clip, |d| d.subviews.first().copied().unwrap_or(0))
}
/// Fits clip views, documents and scrollers below `root` into their scroll views.
pub fn tile(root: Id) {
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        if v == 0 {
            continue;
        }
        let (kind, subs, f) = vread(v, |d| (d.kind, d.subviews.clone(), d.frame));
        if kind == Kind::Scroll {
            tile_one(v, &subs, f);
        }
        stack.extend(subs);
    }
}
fn place(v: Id, f: Rect) {
    let old = vwrite(v, |d| {
        let o = Size { w: d.frame.w, h: d.frame.h };
        d.frame = f;
        o
    });
    resize_subviews(v, old);
}
fn tile_one(sv: Id, subs: &[Id], f: Rect) {
    let clip = clip_of(sv);
    if clip == 0 {
        return;
    }
    // a header clip view sits above the document
    let header = subs.iter().copied().find(|&c| c != clip && vread(c, |d| d.kind == Kind::Clip));
    let hh = header.map_or(0.0, |h| vread(h, |d| d.frame.h));
    let ruler = textkit::ruler(sv);
    let rw = if ruler != 0 { send_f64_0(ruler, sel!("requiredThickness")).clamp(0.0, f.w) } else { 0.0 };
    let area = Rect { x: rw, y: 0.0, w: f.w - rw, h: (f.h - hh).max(0.0) };
    if ruler != 0 {
        place(ruler, Rect { x: 0.0, y: 0.0, w: rw, h: area.h });
    }
    place(clip, area);
    if let Some(h) = header {
        let hf = Rect { x: 0.0, y: f.h - hh, w: f.w, h: hh };
        place(h, hf);
        place(doc_of(h), Rect { x: 0.0, y: 0.0, ..hf });
    }
    let doc = doc_of(clip);
    let dk = vread(doc, |d| d.kind);
    if dk == Kind::TextView {
        textview::fit(doc, Size { w: area.w, h: area.h });
    }
    let df = vread(doc, |d| d.frame);
    let size = match dk {
        Kind::TextView => Size { w: df.w, h: df.h },
        Kind::Text => Size { w: area.w, h: area.h },
        Kind::Table => {
            let (w, h) = table(doc, |t| (t.width(), t.total));
            Size { w: w.max(area.w), h: h.max(area.h) }
        }
        _ => Size { w: if vread(doc, |d| d.autoresize & 2 != 0) { area.w } else { df.w }, h: df.h },
    };
    if doc != 0 && (size.w != df.w || size.h != df.h) {
        place(doc, Rect { w: size.w, h: size.h, ..df });
    }
    let max = (size.h - area.h).max(0.0);
    let y = vwrite(clip, |d| {
        d.scroll = (d.scroll.0.clamp(0.0, (size.w - area.w).max(0.0)), d.scroll.1.clamp(0.0, max));
        d.scroll.1
    });
    let mut first = true;
    for &c in subs {
        if vread(c, |d| d.kind) != Kind::Scroller {
            continue;
        }
        // the vertical scroller is used, the horizontal one stays hidden
        let vertical = std::mem::take(&mut first) && subs.iter().filter(|&&c| vread(c, |d| d.kind == Kind::Scroller)).count() == 1 || vread(c, |d| d.frame.h > d.frame.w);
        vwrite(c, |d| {
            d.hidden = !vertical || max <= 0.0 || dk == Kind::Text;
            if vertical {
                d.frame = Rect { x: f.w - 12.0, y: 0.0, w: 12.0, h: area.h };
                d.num = [if max > 0.0 { y / max } else { 0.0 }, 0.0, if size.h > 0.0 { area.h / size.h } else { 1.0 }, 0.0];
            }
        });
        repaint(c);
    }
}
fn scroll_to(clip: Id, y: f64) {
    let x = vread(clip, |d| d.scroll.0);
    scroll_xy(clip, x, y)
}
fn scroll_xy(clip: Id, x: f64, y: f64) {
    if clip == 0 {
        return;
    }
    vwrite(clip, |d| d.scroll = (x, y));
    let w = vread(clip, |d| d.window);
    if w != 0 {
        relayout(w);
        // everything inside moved over its background
        redraw_tree(clip);
        let sv = vread(clip, |d| d.superview);
        let r = if sv != 0 { textkit::ruler(sv) } else { 0 };
        if r != 0 {
            repaint(r);
        }
        notify(0, 0, "NSViewBoundsDidChangeNotification", clip);
    }
}
fn redraw_tree(v: Id) {
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        repaint(v);
        stack.extend(vread(v, |d| d.subviews.clone()));
    }
}
/// Mouse wheel message. True if a view took it.
pub fn wheel(msg: &MSG) -> bool {
    let notches = ((msg.wParam >> 16) as u16 as i16) as f64 / 120.0;
    let mut p = POINT { x: (msg.lParam & 0xFFFF) as i16 as i32, y: ((msg.lParam >> 16) & 0xFFFF) as i16 as i32 };
    // SAFETY: queries about the window below the pointer.
    let top = unsafe {
        let t = GetAncestor(WindowFromPoint(p), GA_ROOT);
        ScreenToClient(t, &mut p);
        t as usize
    };
    let w = win_of(top);
    if w == 0 {
        return false;
    }
    let s = win::scale_of(top);
    let v = view_at(w, p.x as f64 / s, p.y as f64 / s);
    if v == 0 || vread(v, |d| d.kind == Kind::Text) {
        return false;
    }
    scroll_at(v, if msg.message == 0x020E { (notches, 0.0) } else { (0.0, notches) })
}
/// Innermost visible view at a point of the window (from the top left).
fn view_at(w: Id, x: f64, y: f64) -> Id {
    let (mut best, mut stack) = (0, vec![wread(w, |d| d.content)]);
    while let Some(v) = stack.pop() {
        let (hidden, a, f, subs) = vread(v, |d| (d.hidden, d.abs, d.frame, d.subviews.clone()));
        if v != 0 && !hidden && x >= a.0 && y >= a.1 && x < a.0 + f.w && y < a.1 + f.h {
            best = v;
            // only what lies inside this view counts from here on
            stack = subs;
        }
    }
    best
}
/// Scroll wheel over `v`: the app's own handler, or the surrounding scroll view.
pub fn scroll_at(v: Id, (dx, dy): (f64, f64)) -> bool {
    let mut p = v;
    for _ in 0..200 {
        if p == 0 {
            break;
        }
        if swiftui::wheel(p, dy * 10.0) {
            return true;
        }
        if guest_implements(p, sel!("scrollWheel:")) {
            let w = vread(p, |d| d.window);
            let e = more::set_event(EventData { kind: 22, window: w, mods: key_mods(), delta: (dx * 10.0, dy * 10.0), ..Default::default() });
            send1(p, sel!("scrollWheel:"), e);
            return true;
        }
        if vread(p, |d| d.kind == Kind::Clip) {
            let (y, h_, doc) = vread(p, |d| (d.scroll.1, d.frame.h, d.subviews.first().copied().unwrap_or(0)));
            if vread(doc, |d| d.frame.h) > h_ {
                scroll_to(p, y - dy * 48.0);
                return true;
            }
        }
        p = vread(p, |d| d.superview);
    }
    false
}
extern "sysv64" fn sv_doc(o: Id, _s: Sel) -> Id {
    doc_of(if vread(o, |d| d.kind == Kind::Clip) { o } else { clip_of(o) })
}
extern "sysv64" fn sv_set_doc(o: Id, _s: Sel, v: Id) {
    let mut clip = if vread(o, |d| d.kind == Kind::Clip) { o } else { clip_of(o) };
    if clip == 0 {
        let f = vread(o, |d| d.frame);
        clip = ar(new_view("NSClipView", Rect { x: 0.0, y: 0.0, w: f.w, h: f.h }));
        add_subview(o, clip);
        add_subview(o, ar(new_view("NSScroller", Rect { x: 0.0, y: 0.0, w: 12.0, h: f.h })));
    }
    for c in vread(clip, |d| d.subviews.clone()) {
        remove_from_superview(c);
    }
    add_subview(clip, v);
}
/// The program's own clip view takes the place of ours and keeps the document.
extern "sysv64" fn sv_set_content(o: Id, _s: Sel, v: Id) {
    let old = clip_of(o);
    if v == 0 || v == old {
        return;
    }
    let doc = if old != 0 { doc_of(old) } else { 0 };
    retain(doc);
    if old != 0 {
        remove_from_superview(old);
    }
    add_subview(o, v);
    if doc != 0 && doc_of(v) == 0 {
        remove_from_superview(doc);
        add_subview(v, doc);
    }
    release(doc);
    if !vread(o, |d| d.subviews.iter().any(|c| c != &v)) {
        let f = vread(o, |d| d.frame);
        add_subview(o, ar(new_view("NSScroller", Rect { x: 0.0, y: 0.0, w: 12.0, h: f.h })));
    }
}
extern "sysv64" fn sv_content(o: Id, _s: Sel) -> Id {
    clip_of(o)
}
extern "sysv64" fn sv_visible(o: Id, _s: Sel) -> Rect {
    let c = if vread(o, |d| d.kind == Kind::Clip) { o } else { clip_of(o) };
    vread(c, |d| Rect { x: d.scroll.0, y: d.scroll.1, w: d.frame.w, h: d.frame.h })
}
extern "sysv64" fn sv_enclosing(o: Id, _s: Sel) -> Id {
    let mut p = vread(o, |d| d.superview);
    for _ in 0..200 {
        if p == 0 || vread(p, |d| d.kind == Kind::Scroll) {
            return p;
        }
        p = vread(p, |d| d.superview);
    }
    0
}
extern "sysv64" fn cv_scroll(o: Id, _s: Sel, p: Point) {
    scroll_to(o, p.y)
}
extern "sysv64" fn v_scroll_visible(o: Id, _s: Sel, r: Rect) -> i8 {
    let sv = sv_enclosing(o, 0);
    let clip = clip_of(sv);
    if clip != 0 {
        let (y, hh) = vread(clip, |d| (d.scroll.1, d.frame.h));
        let t = if r.y < y { r.y } else { (r.y + r.h - hh).max(y) };
        scroll_to(clip, t);
    }
    (clip != 0) as i8
}

pub fn new_view(cls: &str, f: Rect) -> Id {
    send_id_rect(send0(host_class(cls), sel!("alloc")), sel!("initWithFrame:"), f)
}

// ---------------------------------------------------------------- NSTableView

#[derive(Default)]
pub struct Col {
    pub w: f64,
    pub title: String,
    pub hidden: bool,
}
pub fn col<R: Default>(o: Id, f: impl FnOnce(&mut Col) -> R) -> R {
    if o != 0 && any(o, |_: &mut Col| ()).is_none() {
        set_any(o, Col { w: 100.0, ..Default::default() });
    }
    any(o, f).unwrap_or_default()
}
#[path = "rich.rs"]
pub mod rich;
#[path = "textkit.rs"]
pub mod textkit;
#[path = "textview.rs"]
pub mod textview;
use rich::*;
#[path = "outline.rs"]
pub mod outline;
#[derive(Default)]
pub struct TableData {
    pub cols: Vec<Id>,
    pub row_h: f64,
    pub gap: (f64, f64),
    pub multi: bool,
    pub double: Sel,
    /// Identifier → NSNib.
    pub nibs: Vec<(String, Id)>,
    pub source: Id,
    pub sel: Vec<i64>,
    pub rows: i64,
    pub cells: Vec<Vec<Id>>,
    /// Opening arrows of an outline.
    pub arrows: Vec<Id>,
    pub ys: Vec<f64>,
    pub heights: Vec<f64>,
    pub total: f64,
    pub clicked: i64,
    /// New data source, rows not asked for yet.
    pub dirty: bool,
    pub widths: Vec<f64>,
    /// Only for NSOutlineView.
    pub outline: Option<outline::Outline>,
}
impl TableData {
    fn width(&self) -> f64 {
        self.widths.iter().map(|w| w + self.gap.0).sum()
    }
}
pub fn table<R: Default>(o: Id, f: impl FnOnce(&mut TableData) -> R) -> R {
    vwrite(o, |d| d.table.as_mut().map(|t| f(t)).unwrap_or_default())
}

fn reload(o: Id) {
    put_dirty(o, false);
    let (src, del) = (table(o, |t| t.source), vread(o, |d| d.delegate));
    let tree = outline::is(o);
    let count = if tree { outline::rows(o, src) } else if responds(src, sel!("numberOfRowsInTableView:")) { send1(src, sel!("numberOfRowsInTableView:"), o) as i64 } else { 0 };
    let cols = table(o, |t| t.cols.clone());
    let widths: Vec<f64> = cols.iter().map(|&c| col(c, |c| if c.hidden { 0.0 } else { c.w })).collect();
    let w = vread(o, |d| d.window);
    hold(w, || {
        for c in table(o, |t| std::mem::take(&mut t.cells)).into_iter().flatten().chain(table(o, |t| std::mem::take(&mut t.arrows))).filter(|&c| c != 0) {
            remove_from_superview(c);
        }
        let (row_h, gap) = table(o, |t| (t.row_h, t.gap));
        let (mut y, mut ys, mut hs, mut cells, mut arrows) = (0.0, Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let own_h = responds(del, if tree { sel!("outlineView:heightOfRowByItem:") } else { sel!("tableView:heightOfRow:") });
        let by_view = responds(del, if tree { sel!("outlineView:viewForTableColumn:item:") } else { sel!("tableView:viewForTableColumn:row:") });
        let all_w: f64 = widths.iter().sum::<f64>().max(vread(o, |d| d.frame.w) - gap.0);
        // every row gets its views; far more rows than anyone scrolls through are cut off
        for row in 0..count.clamp(0, 3000) {
            let rh = if own_h { height_of_row(del, o, row) } else { row_h };
            let mut x = 0.0;
            let mut line = Vec::new();
            let group = tree && outline::is_group(o, del, row);
            let shift = if tree && !group { outline::indent(o, row) } else { 0.0 };
            if let Some(a) = outline::arrow(o, row).filter(|_| tree) {
                let l = send1(host_class("NSTextField"), sel!("labelWithString:"), str_ar(a));
                vwrite(l, |d| d.autoresize = 0);
                add_subview(o, l);
                set_view_frame(l, Rect { x: shift - 14.0, y: y + gap.1 / 2.0 + (rh - 18.0) / 2.0, w: 14.0, h: 18.0 });
                arrows.push(l);
            }
            for (at, (&c, &cw)) in cols.iter().zip(&widths).enumerate() {
                if group && at > 0 {
                    break;
                }
                let c = if group { 0 } else { c };
                let cw = if group { all_w } else if at == 0 { cw - shift } else { cw };
                if at == 0 {
                    x += shift;
                }
                let v = if cw <= 0.0 {
                    0
                } else if by_view && tree {
                    send3(del, sel!("outlineView:viewForTableColumn:item:"), o, c, outline::item(o, row))
                } else if tree {
                    let val = send3(src, sel!("outlineView:objectValueForTableColumn:byItem:"), o, c, outline::item(o, row));
                    send1(host_class("NSTextField"), sel!("labelWithString:"), str_ar(&if val == 0 { String::new() } else { describe(val) }))
                } else if by_view {
                    send3(del, sel!("tableView:viewForTableColumn:row:"), o, c, row as usize)
                } else if responds(src, sel!("tableView:objectValueForTableColumn:row:")) {
                    let val = send3(src, sel!("tableView:objectValueForTableColumn:row:"), o, c, row as usize);
                    send1(host_class("NSTextField"), sel!("labelWithString:"), str_ar(&if val == 0 { String::new() } else { describe(val) }))
                } else {
                    0
                };
                if v != 0 && is_view(v) {
                    let hh = if by_view { rh } else { rh.min(20.0) };
                    vwrite(v, |d| d.autoresize = 0); // the table places its cells
                    add_subview(o, v);
                    set_view_frame(v, Rect { x: x + gap.0 / 2.0, y: y + gap.1 / 2.0 + (rh - hh) / 2.0, w: cw, h: hh });
                }
                line.push(v);
                x += cw + gap.0;
            }
            ys.push(y);
            hs.push(rh);
            cells.push(line);
            y += rh + gap.1;
        }
        table(o, |t| {
            t.rows = count;
            t.cells = cells;
            t.arrows = arrows;
            t.ys = ys;
            t.heights = hs;
            t.total = y;
            t.widths = widths;
            t.sel.retain(|&r| r < count);
        });
        let f = vread(o, |d| d.frame);
        set_view_frame(o, Rect { h: y.max(f.h.min(y.max(1.0))), ..f });
    });
    repaint(o);
}
fn height_of_row(del: Id, o: Id, row: i64) -> f64 {
    if outline::is(o) {
        let ir = imp_for(del, sel!("outlineView:heightOfRowByItem:"));
        // SAFETY: signature of the NSOutlineViewDelegate method.
        let f: extern "sysv64" fn(Id, Sel, Id, Id) -> f64 = unsafe { std::mem::transmute(ir.imp) };
        return f(ir.recv, sel!("outlineView:heightOfRowByItem:"), o, outline::item(o, row)).clamp(1.0, 10_000.0);
    }
    let ir = imp_for(del, sel!("tableView:heightOfRow:"));
    // SAFETY: signature of the NSTableViewDelegate method.
    let f: extern "sysv64" fn(Id, Sel, Id, i64) -> f64 = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, sel!("tableView:heightOfRow:"), o, row).clamp(1.0, 10_000.0)
}
fn row_at(o: Id, y: f64) -> i64 {
    table(o, |t| t.ys.iter().zip(&t.heights).position(|(&a, &hh)| y >= a && y < a + hh + t.gap.1).map_or(0, |i| i as i64 + 1)) - 1
}
fn table_click(o: Id, x: f64, y: f64) {
    static LAST: Mutex<Option<(Id, i64, std::time::Instant)>> = Mutex::new(None);
    let row = row_at(o, y);
    let tree = outline::is(o);
    if tree && outline::click(o, row, x) {
        return;
    }
    let twice = {
        let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let t = l.is_some_and(|(a, r, at)| a == o && r == row && at.elapsed().as_millis() < 500);
        *l = Some((o, row, std::time::Instant::now()));
        t
    };
    table(o, |t| t.clicked = row);
    let del = vread(o, |d| d.delegate);
    let tree_ok = !tree || row < 0 || !responds(del, sel!("outlineView:shouldSelectItem:")) || send2(del, sel!("outlineView:shouldSelectItem:"), o, outline::item(o, row)) & 0xFF != 0;
    let ok = row < 0 || tree_ok && (!responds(del, sel!("tableView:shouldSelectRow:")) || send2(del, sel!("tableView:shouldSelectRow:"), o, row as usize) & 0xFF != 0);
    if ok {
        let toggle = table(o, |t| t.multi) && key_mods() & (1 << 20) != 0;
        let mut s = if toggle { table(o, |t| t.sel.clone()) } else { Vec::new() };
        if toggle && s.contains(&row) {
            s.retain(|&r| r != row);
        } else if row >= 0 {
            s.push(row);
        }
        select_rows(o, s);
    }
    act(o);
    let d = table(o, |t| t.double);
    if twice && d != 0 {
        send_action(d, vread(o, |d| d.target), o);
    }
}
pub fn select_rows(o: Id, mut s: Vec<i64>) {
    s.sort_unstable();
    s.dedup();
    if table(o, |t| std::mem::replace(&mut t.sel, s.clone()) == s) {
        return;
    }
    repaint(o);
    redraw_tree(o);
    let d = vread(o, |d| d.delegate);
    if outline::is(o) {
        return notify(d, sel!("outlineViewSelectionDidChange:"), "NSOutlineViewSelectionDidChangeNotification", o);
    }
    notify(d, sel!("tableViewSelectionDidChange:"), "NSTableViewSelectionDidChangeNotification", o);
}
extern "sysv64" fn tv_reload(o: Id, _s: Sel) {
    reload(o)
}
extern "sysv64" fn tv_reload_some(o: Id, _s: Sel, _r: Id, _c: Id) {
    reload(o)
}
extern "sysv64" fn tv_set_source(o: Id, _s: Sel, v: Id) {
    table(o, |t| t.source = v);
    reload_soon(o);
}
/// AppKit asks a new data source on the next turn of the run loop, not while a nib
/// is still connecting its objects.
fn reload_soon(o: Id) {
    if put_dirty(o, true) {
        return;
    }
    retain(o);
    crate::macrt::objc::dispatch::main_async(crate::macrt::arm::sig::note(file!(), stringify!(reload_due), reload_due as *const () as usize), o);
}
fn put_dirty(o: Id, on: bool) -> bool {
    table(o, |t| std::mem::replace(&mut t.dirty, on))
}
extern "sysv64" fn reload_due(o: Id) {
    if table(o, |t| t.dirty) {
        reload(o);
    }
    release(o);
}
extern "sysv64" fn tv_source(o: Id, _s: Sel) -> Id {
    table(o, |t| t.source)
}
extern "sysv64" fn tv_set_delegate(o: Id, _s: Sel, v: Id) {
    vwrite(o, |d| d.delegate = v);
    if table(o, |t| t.source) != 0 {
        reload_soon(o);
    }
}
extern "sysv64" fn tv_rows(o: Id, _s: Sel) -> i64 {
    if table(o, |t| t.dirty) {
        reload(o);
    }
    table(o, |t| t.rows)
}
extern "sysv64" fn tv_cols(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&table(o, |t| t.cols.clone())))
}
extern "sysv64" fn tv_ncols(o: Id, _s: Sel) -> i64 {
    table(o, |t| t.cols.len()) as i64
}
extern "sysv64" fn tv_add_col(o: Id, _s: Sel, c: Id) {
    retain(c);
    table(o, |t| t.cols.push(c));
}
extern "sysv64" fn tv_col_with_id(o: Id, _s: Sel, id: Id) -> Id {
    let n = nsstr(id);
    table(o, |t| t.cols.clone()).into_iter().find(|&c| nsstr(get(c, "identifier")) == n).unwrap_or(0)
}
extern "sysv64" fn tv_selected(o: Id, _s: Sel) -> i64 {
    table(o, |t| t.sel.last().copied().unwrap_or(-1) + 1) - 1
}
extern "sysv64" fn tv_clicked(o: Id, _s: Sel) -> i64 {
    table(o, |t| t.clicked)
}
extern "sysv64" fn tv_nselected(o: Id, _s: Sel) -> i64 {
    table(o, |t| t.sel.len()) as i64
}
extern "sysv64" fn tv_selection(o: Id, _s: Sel) -> Id {
    let i = send0(host_class("NSMutableIndexSet"), sel!("indexSet"));
    for r in table(o, |t| t.sel.clone()) {
        send1(i, sel!("addIndex:"), r as usize);
    }
    i
}
extern "sysv64" fn tv_select(o: Id, _s: Sel, set: Id, extend: u64) {
    let mut v = if on(extend) { table(o, |t| t.sel.clone()) } else { Vec::new() };
    let mut i = send0(set, sel!("firstIndex")) as i64;
    while i >= 0 && i != i64::MAX && v.len() < 100_000 {
        v.push(i);
        i = send1(set, sel!("indexGreaterThanIndex:"), i as usize) as i64;
    }
    select_rows(o, v);
}
extern "sysv64" fn tv_deselect(o: Id, _s: Sel, _x: Id) {
    select_rows(o, Vec::new())
}
extern "sysv64" fn tv_row_h(o: Id, _s: Sel) -> f64 {
    table(o, |t| t.row_h)
}
extern "sysv64" fn tv_set_row_h(o: Id, _s: Sel, v: f64) {
    table(o, |t| t.row_h = v.max(1.0));
}
extern "sysv64" fn tv_set_gap(o: Id, _s: Sel, z: Size) {
    table(o, |t| t.gap = (z.w, z.h));
}
extern "sysv64" fn tv_set_multi(o: Id, _s: Sel, b: u64) {
    table(o, |t| t.multi = on(b));
}
extern "sysv64" fn tv_set_double(o: Id, _s: Sel, a: Sel) {
    table(o, |t| t.double = a);
}
extern "sysv64" fn tv_row_for(o: Id, _s: Sel, v: Id) -> i64 {
    let mut p = v;
    for _ in 0..200 {
        if p == 0 || vread(p, |d| d.superview) == o {
            break;
        }
        p = vread(p, |d| d.superview);
    }
    table(o, |t| t.cells.iter().position(|r| p != 0 && r.contains(&p)).map_or(0, |i| i as i64 + 1)) - 1
}
extern "sysv64" fn tv_col_for(o: Id, s: Sel, v: Id) -> i64 {
    let r = tv_row_for(o, s, v);
    let mut p = v;
    while p != 0 && vread(p, |d| d.superview) != o {
        p = vread(p, |d| d.superview);
    }
    table(o, |t| t.cells.get(r.max(0) as usize).and_then(|l| l.iter().position(|&c| c == p && p != 0)).map_or(0, |i| i as i64 + 1)) - 1
}
extern "sysv64" fn tv_cell(o: Id, _s: Sel, c: i64, r: i64, _make: u64) -> Id {
    table(o, |t| t.cells.get(r.max(0) as usize).and_then(|l| l.get(c.max(0) as usize)).copied().unwrap_or(0))
}
extern "sysv64" fn tv_row_rect(o: Id, _s: Sel, r: i64) -> Rect {
    let w = vread(o, |d| d.frame.w);
    let (y, hh) = table(o, |t| (t.ys.get(r.max(0) as usize).copied().unwrap_or(0.0), t.heights.get(r.max(0) as usize).copied().unwrap_or(0.0) + t.gap.1));
    Rect { x: 0.0, y, w, h: hh }
}
extern "sysv64" fn tv_scroll_row(o: Id, s: Sel, r: i64) {
    v_scroll_visible(o, 0, tv_row_rect(o, s, r));
}
extern "sysv64" fn tv_make(o: Id, _s: Sel, id: Id, owner: Id) -> Id {
    let name = nsstr(id);
    let Some(n) = vread(o, |d| d.table.as_ref().and_then(|t| t.nibs.iter().find(|n| n.0 == name).map(|n| n.1))) else { return 0 };
    let Some(bytes) = any(n, |b: &mut Vec<u8>| b.clone()) else { return 0 };
    match nib::load_bytes(&bytes, &name, std::path::Path::new(""), owner, &[], get(owner, "storyboard"), "Main") {
        Ok(l) => {
            let v = l.top.into_iter().find(|&v| is_view(v)).unwrap_or(0);
            if v != 0 {
                put(v, "identifier", id);
            }
            v
        }
        Err(e) => fatal(&e),
    }
}
extern "sysv64" fn tv_set_bg(o: Id, _s: Sel, c: Id) {
    let c = color_of(c).filter(|c| c[3] > 0.0);
    vwrite(o, |d| d.fill = c);
    repaint(o);
}
extern "sysv64" fn co_init(o: Id, _s: Sel, id: Id) -> Id {
    put(o, "identifier", id);
    o
}
extern "sysv64" fn co_width(o: Id, _s: Sel) -> f64 {
    col(o, |c| c.w)
}
extern "sysv64" fn co_set_width(o: Id, _s: Sel, w: f64) {
    col(o, |c| c.w = w)
}
extern "sysv64" fn co_title(o: Id, _s: Sel) -> Id {
    str_ar(&col(o, |c| c.title.clone()))
}
extern "sysv64" fn co_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    col(o, |c| c.title = t)
}
extern "sysv64" fn co_set_hidden(o: Id, _s: Sel, b: u64) {
    col(o, |c| c.hidden = on(b))
}
slot!(g_ident, s_ident, "identifier");
slot!(g_text_field, s_text_field, "textField");
slot!(g_image_view, s_image_view, "imageView");
slot!(g_object_value, s_object_value, "objectValue");

// ---------------------------------------------------------------- NSTextView

fn tx_get(o: Id) -> String {
    let (hw, t) = vread(o, |d| (d.hwnd, d.text.clone()));
    if hw != 0 { win::get_text(hw).replace("\r\n", "\n") } else { t }
}
fn tx_set(o: Id, t: &str) {
    let hw = vwrite(o, |d| {
        d.text = t.into();
        d.hwnd
    });
    if hw != 0 {
        win::set_text(hw, &t.replace('\n', "\r\n"));
    }
}
extern "sysv64" fn tx_string(o: Id, _s: Sel) -> Id {
    str_ar(&tx_get(o))
}
extern "sysv64" fn tx_set_string(o: Id, _s: Sel, t: Id) {
    tx_set(o, &nsstr(t))
}
extern "sysv64" fn tx_insert(o: Id, _s: Sel, t: Id) {
    let t = if is_kind(t, "NSAttributedString") { nsstr(send0(t, sel!("string"))) } else { nsstr(t) };
    let hw = vread(o, |d| d.hwnd);
    if hw == 0 {
        return tx_set(o, &(tx_get(o) + &t));
    }
    let w = wide(&t.replace('\n', "\r\n"));
    // SAFETY: EM_REPLACESEL on our own edit control.
    unsafe { SendMessageW(h(hw), 0x00C2, 1, w.as_ptr() as isize) };
}
extern "sysv64" fn tx_insert_range(o: Id, s: Sel, t: Id, _loc: usize, _len: usize) {
    tx_insert(o, s, t)
}
extern "sysv64" fn tx_to_end(o: Id, _s: Sel) {
    let hw = vread(o, |d| d.hwnd);
    if hw != 0 {
        // SAFETY: EM_LINESCROLL on our own edit control.
        unsafe { SendMessageW(h(hw), 0x00B6, 0, 1_000_000) };
    }
}
extern "sysv64" fn tx_to_range(o: Id, s: Sel, _loc: usize, _len: usize) {
    tx_to_end(o, s)
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Range {
    pub loc: usize,
    pub len: usize,
}
extern "sysv64" fn tx_selected(o: Id, _s: Sel) -> Range {
    let hw = vread(o, |d| d.hwnd);
    let (mut a, mut b) = (0u32, 0u32);
    if hw != 0 {
        // SAFETY: EM_GETSEL with two out-pointers.
        unsafe { SendMessageW(h(hw), 0x00B0, &raw mut a as usize, &raw mut b as isize) };
    }
    Range { loc: a as usize, len: b.saturating_sub(a) as usize }
}
extern "sysv64" fn tx_set_editable(o: Id, _s: Sel, b: u64) {
    let hw = vwrite(o, |d| {
        d.editable = on(b);
        d.hwnd
    });
    if hw != 0 {
        // SAFETY: EM_SETREADONLY on our own edit control.
        unsafe { SendMessageW(h(hw), 0x00CF, !on(b) as usize, 0) };
    }
}
extern "sysv64" fn tx_is_editable(o: Id, _s: Sel) -> i8 {
    vread(o, |d| d.editable) as i8
}
// ---------------------------------------------------------------- attributed strings

pub fn wrapped_text(t: &str, f: FontSpec, w: f64) -> Size {
    let r = wrapped(t, f, Size { w, h: 0.0 });
    Size { w: r.w, h: r.h }
}
fn wrapped(t: &str, f: FontSpec, max: Size) -> Rect {
    let (w, hh) = win::measure(t, f.size, f.bold, f.mono);
    if max.w > 0.0 && w > max.w {
        let lines = (w / max.w).ceil();
        return Rect { x: 0.0, y: 0.0, w: max.w, h: hh * lines };
    }
    Rect { x: 0.0, y: 0.0, w, h: hh }
}
extern "sysv64" fn st_bounds(o: Id, _s: Sel, max: Size, _opts: u64, a: Id, _ctx: Id) -> Rect {
    wrapped(&nsstr(o), text_attrs(a).0, max)
}
extern "sysv64" fn st_draw_opts(o: Id, _s: Sel, r: Rect, _opts: u64, a: Id, _ctx: Id) {
    draw_text(&nsstr(o), r, a, true)
}
extern "sysv64" fn st_size(o: Id, _s: Sel, a: Id) -> Size {
    let f = text_attrs(a).0;
    let (w, h) = win::measure(&nsstr(o), f.size, f.bold, f.mono);
    Size { w, h }
}
extern "sysv64" fn st_draw_at(o: Id, _s: Sel, p: Point, a: Id) {
    let (t, f) = (nsstr(o), text_attrs(a).0);
    let (w, h) = win::measure(&t, f.size, f.bold, f.mono);
    draw_text(&t, Rect { x: p.x, y: p.y, w, h }, a, false)
}
extern "sysv64" fn st_draw_in(o: Id, _s: Sel, r: Rect, a: Id) {
    draw_text(&nsstr(o), r, a, true)
}
extern "sysv64" fn lo_point(o: Id, _s: Sel) -> Id {
    match send1(o, sel!("objectForKey:"), str_ar("NSLocaleDecimalSeparator")) {
        0 => str_ar("."),
        s => s,
    }
}
/// `setAttributedStringValue:` / `setAttributedTitle:`: text plus font and colour of the first run.
extern "sysv64" fn c_set_rich(o: Id, _s: Sel, t: Id) {
    let r = rich(t);
    let a = r.at(0).1;
    let (f, c) = (attr_lookup(a, "NSFontAttributeName"), attr_lookup(a, "NSForegroundColorAttributeName"));
    if f != 0 {
        c_set_font(o, 0, f);
    }
    if c != 0 {
        t_set_text_color(o, 0, c);
    }
    let align = any(attr_lookup(a, "NSParagraphStyleAttributeName"), |p: &mut Para| p.align).unwrap_or(0);
    if align != 0 {
        vwrite(o, |d| d.alignment = align);
    }
    set_control_text(o, &r.string());
}
extern "sysv64" fn c_rich(o: Id, _s: Sel) -> Id {
    let f = c_font(o, 0);
    let a = ar(foundation::new_dict(&[(str_ar("NSFontAttributeName"), f)]));
    new_rich("NSAttributedString", Rich::new(control_text(o).encode_utf16().collect(), a))
}

#[derive(Default, Clone)]
pub struct Para {
    pub align: u64,
    pub brk: u64,
    pub spacing: f64,
    pub mult: f64,
    pub min: f64,
    pub max: f64,
    pub before: f64,
    pub after: f64,
    pub head: f64,
    pub first: f64,
    pub tail: f64,
    /// Distance of the tab stops that follow the last of `tabs`.
    pub tab: f64,
    pub tabs: Vec<f64>,
}
/// Alignment stored in a text's attributes (0 left, 1 right, 2 centre).
pub fn attr_align(attrs: Id) -> u64 {
    any(attr_lookup(attrs, "NSParagraphStyleAttributeName"), |p: &mut Para| p.align).unwrap_or(0)
}
fn para<R: Default>(o: Id, f: impl FnOnce(&mut Para) -> R) -> R {
    if any(o, |_: &mut Para| ()).is_none() {
        set_any(o, Para::default());
    }
    any(o, f).unwrap_or_default()
}
extern "sysv64" fn ps_default(_c: usize, _s: Sel) -> Id {
    ar(create_instance(host_class("NSParagraphStyle"), 0))
}
extern "sysv64" fn ps_copy(o: Id, _s: Sel, _z: usize) -> Id {
    let n = create_instance(host_class("NSMutableParagraphStyle"), 0);
    let p = para(o, |p| p.clone());
    set_any(n, p);
    n
}
extern "sysv64" fn ps_align(o: Id, _s: Sel) -> u64 {
    para(o, |p| p.align)
}
extern "sysv64" fn ps_set_align(o: Id, _s: Sel, a: u64) {
    para(o, |p| p.align = a)
}
extern "sysv64" fn ps_break(o: Id, _s: Sel) -> u64 {
    para(o, |p| p.brk)
}
extern "sysv64" fn ps_set_break(o: Id, _s: Sel, a: u64) {
    para(o, |p| p.brk = a)
}
macro_rules! para_field {
    ($($get:ident $set:ident $f:ident),*) => { $(
        extern "sysv64" fn $get(o: Id, _s: Sel) -> f64 {
            para(o, |p| p.$f)
        }
        extern "sysv64" fn $set(o: Id, _s: Sel, v: f64) {
            para(o, |p| p.$f = v)
        }
    )* };
}
para_field!(ps_mult ps_set_mult mult, ps_min ps_set_min min, ps_max ps_set_max max, ps_before ps_set_before before, ps_after ps_set_after after,
    ps_head ps_set_head head, ps_first ps_set_first first, ps_tail ps_set_tail tail, ps_tab ps_set_tab tab);
extern "sysv64" fn ps_tabs(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = para(o, |p| p.tabs.clone())
        .into_iter()
        .map(|x| {
            let t = ar(create_instance(host_class("NSTextTab"), 0));
            set_any(t, x);
            t
        })
        .collect();
    ar(foundation::new_array(&v))
}
extern "sysv64" fn ps_set_tabs(o: Id, _s: Sel, a: Id) {
    let v: Vec<f64> = foundation::array_items(a).into_iter().map(|t| send_f64_0(t, sel!("location"))).collect();
    para(o, |p| p.tabs = v)
}
extern "sysv64" fn ps_add_tab(o: Id, _s: Sel, t: Id) {
    let x = send_f64_0(t, sel!("location"));
    para(o, |p| {
        p.tabs.push(x);
        p.tabs.sort_by(f64::total_cmp);
    })
}
extern "sysv64" fn ps_assign(o: Id, _s: Sel, q: Id) {
    let v = para(q, |p| p.clone());
    set_any(o, v);
}
extern "sysv64" fn ps_equal(o: Id, _s: Sel, q: Id) -> i8 {
    if o == q {
        return 1;
    }
    if q == 0 || !is_kind(q, "NSParagraphStyle") {
        return 0;
    }
    let key = |p: &mut Para| ((p.align, p.brk), [p.spacing, p.mult, p.min, p.max, p.before, p.after, p.head, p.first, p.tail, p.tab], p.tabs.clone());
    (para(o, key) == para(q, key)) as i8
}
extern "sysv64" fn ps_spacing(o: Id, _s: Sel) -> f64 {
    para(o, |p| p.spacing)
}
extern "sysv64" fn ps_set_spacing(o: Id, _s: Sel, a: f64) {
    para(o, |p| p.spacing = a)
}

// ---------------------------------------------------------------- tab views

extern "sysv64" fn ti_init_id(o: Id, _s: Sel, id: Id) -> Id {
    put(o, "identifier", id);
    o
}
extern "sysv64" fn ti_with_vc(c: usize, _s: Sel, vc: Id) -> Id {
    let o = ar(create_instance(c, 0));
    put(o, "viewController", vc);
    put(o, "label", get(vc, "title"));
    o
}
slot!(ti_label, ti_set_label, "label");
slot!(ti_image, ti_set_image, "image");
slot!(ti_vc, ti_set_vc, "viewController");
/// Label of a tab: its own or the title of its controller.
fn label_of(it: Id) -> String {
    match get(it, "label") {
        0 => {
            let vc = get(it, "viewController");
            nsstr(if vc != 0 { send0(vc, sel!("title")) } else { 0 })
        }
        l => nsstr(l),
    }
}
/// Controller of the tab a tab view controller shows.
pub fn shown_tab(o: Id) -> Id {
    let t = if is_kind(o, "NSTabViewController") { get(o, "tabView") } else { 0 };
    tabs(t).get(vread(t, |d| d.selected).max(0) as usize).map_or(0, |&i| get(i, "viewController"))
}
extern "sysv64" fn ti_set_view(o: Id, _s: Sel, v: Id) {
    put(o, "view", v)
}
extern "sysv64" fn ti_view(o: Id, _s: Sel) -> Id {
    match get(o, "view") {
        0 => {
            let v = send0(get(o, "viewController"), sel!("view"));
            put(o, "view", v);
            v
        }
        v => v,
    }
}
fn tabs(o: Id) -> Vec<Id> {
    foundation::array_items(get(o, "tabItems"))
}
extern "sysv64" fn tb_items(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&tabs(o)))
}
extern "sysv64" fn tb_add(o: Id, _s: Sel, it: Id) {
    let mut v = tabs(o);
    v.push(it);
    put(o, "tabItems", ar(foundation::new_array(&v)));
    if v.len() == 1 {
        tb_show(o, 0);
    }
}
extern "sysv64" fn tb_at(o: Id, _s: Sel, i: i64) -> Id {
    tabs(o).get(i.max(0) as usize).copied().unwrap_or(0)
}
extern "sysv64" fn tb_count(o: Id, _s: Sel) -> i64 {
    tabs(o).len() as i64
}
extern "sysv64" fn tb_selected(o: Id, _s: Sel) -> Id {
    tabs(o).get(vread(o, |d| d.selected).max(0) as usize).copied().unwrap_or(0)
}
extern "sysv64" fn tb_index(o: Id, _s: Sel, it: Id) -> i64 {
    tabs(o).iter().position(|&x| x == it).map_or(i64::MAX, |i| i as i64)
}
extern "sysv64" fn tb_select_at(o: Id, _s: Sel, i: i64) {
    tb_show(o, i)
}
extern "sysv64" fn tb_select(o: Id, s: Sel, it: Id) {
    tb_show(o, tb_index(o, s, it))
}
extern "sysv64" fn tb_select_id(o: Id, _s: Sel, id: Id) {
    let n = nsstr(id);
    if let Some(i) = tabs(o).iter().position(|&t| nsstr(get(t, "identifier")) == n) {
        tb_show(o, i as i64);
    }
}
/// Switches a tab view to tab `i`.
fn tb_show(o: Id, i: i64) {
    let items = tabs(o);
    let Some(&it) = items.get(i.max(0) as usize) else { return };
    let del = vread(o, |d| d.delegate);
    if responds(del, sel!("tabView:willSelectTabViewItem:")) {
        send2(del, sel!("tabView:willSelectTabViewItem:"), o, it);
    }
    let (shown, f, plain) = vread(o, |d| (d.subviews.clone(), d.frame, d.box_type != 0));
    let v = ti_view(it, 0);
    let old = shown.into_iter().find(|&c| items.iter().any(|&t| get(t, "view") == c)).unwrap_or(0);
    let top = if plain { 0.0 } else { 28.0 };
    if old != v {
        let (a, b) = (items.iter().copied().find(|&t| get(t, "view") == old).unwrap_or(0), get(it, "viewController"));
        if old != 0 {
            remove_from_superview(old);
            more::vc_appear(get(a, "viewController"), false);
        }
        if v != 0 {
            vwrite(v, |d| d.hidden = false);
            let n = vread(v, |d| d.frame);
            if get(it, "naturalW") == 0 && n.w > 0.0 && n.h > 0.0 {
                put(it, "naturalW", foundation::num_ar(foundation::Num::D(n.w)));
                put(it, "naturalH", foundation::num_ar(foundation::Num::D(n.h)));
            }
            add_subview(o, v);
            set_view_frame(v, Rect { x: 0.0, y: 0.0, w: f.w, h: (f.h - top).max(0.0) });
            fit_window(o, it);
            let f = vread(o, |d| d.frame);
            set_view_frame(v, Rect { x: 0.0, y: 0.0, w: f.w, h: (f.h - top).max(0.0) });
        }
        if vread(o, |d| d.window) != 0 {
            more::vc_appear(b, true);
        }
    }
    vwrite(o, |d| d.selected = i);
    if !plain {
        tab_bar(o, &items);
    }
    if responds(del, sel!("tabView:didSelectTabViewItem:")) {
        send2(del, sel!("tabView:didSelectTabViewItem:"), o, it);
    }
}
/// Windows whose toolbar holds the tabs take the size of the chosen page.
fn fit_window(t: Id, it: Id) {
    let (w, vc) = vread(t, |d| (d.window, d.delegate));
    if w == 0 || get(w, "contentVC") != vc || get(it, "naturalW") == 0 || !is_kind(vc, "NSTabViewController") {
        return;
    }
    let style = get(vc, "tabStyle");
    if style == 0 || send_i64_0(style, sel!("integerValue")) != 2 {
        return;
    }
    let (nw, nh) = (send_f64_0(get(it, "naturalW"), sel!("doubleValue")), send_f64_0(get(it, "naturalH"), sel!("doubleValue")));
    w_set_content_size(w, 0, Size { w: nw, h: nh });
    let (v, f) = (get(it, "view"), vread(t, |d| d.frame));
    set_view_frame(v, Rect { x: 0.0, y: 0.0, w: f.w, h: f.h });
}
/// Segmented bar of a tab view that draws its own tabs.
fn tab_bar(o: Id, items: &[Id]) {
    let mut bar = get(o, "tabBar");
    if bar == 0 {
        bar = ar(new_view("NSSegmentedControl", Rect::default()));
        put(o, "tabBar", bar);
        add_subview(o, bar);
        send1(bar, sel!("setTarget:"), o);
        send1(bar, sel!("setAction:"), sel!("_machdockTab:"));
    }
    let (f, i) = vread(o, |d| (d.frame, d.selected));
    let segs: Vec<Segment> = items.iter().map(|&t| Segment { label: label_of(t), ..Default::default() }).collect();
    vwrite(bar, |d| {
        d.segments = segs;
        d.selected = i;
        d.autoresize = 5 | 8;
    });
    let w = more::segments_width(bar).min(f.w);
    set_view_frame(bar, Rect { x: (f.w - w) / 2.0, y: f.h - 26.0, w, h: 24.0 });
}
extern "sysv64" fn tb_from_bar(o: Id, _s: Sel, bar: Id) {
    tb_show(o, vread(bar, |d| d.selected))
}
/// Translated titles can be longer than the archived frames: lets check boxes and
/// radio buttons grow and moves what stands right of them.
pub fn make_room(v: Id) {
    let subs = vread(v, |d| d.subviews.clone());
    let width = vread(v, |d| d.frame.w);
    for &c in &subs {
        make_room(c);
        let Some((ty, f, text, font)) = vread(c, |d| (d.kind == Kind::Button && matches!(d.btn_type, 3 | 4)).then(|| (d.btn_type, d.frame, d.text.clone(), view_font(d)))) else { continue };
        let _ = ty;
        let need = win::measure(&text, font.size, font.bold, font.mono).0 + 22.0;
        if need <= f.w || f.w <= 0.0 {
            continue;
        }
        let right: Vec<(Id, Rect)> = subs
            .iter()
            .map(|&o| (o, vread(o, |d| d.frame)))
            .filter(|(o, r)| *o != c && r.x >= f.x + f.w - 4.0 && r.y < f.y + f.h && r.y + r.h > f.y)
            .collect();
        let end = right.iter().map(|r| r.1.x + r.1.w).fold(f.x + f.w, f64::max);
        let grow = (need - f.w).min(width - 8.0 - end);
        if grow <= 0.0 {
            continue;
        }
        for (o, r) in right {
            set_view_frame(o, Rect { x: r.x + grow, ..r });
        }
        set_view_frame(c, Rect { w: f.w + grow, ..f });
    }
}
/// Called when a nib has filled the tab view.
pub fn tab_view_ready(o: Id, items: &[Id], plain: bool) {
    // the archived background view is AppKit's own business
    for c in vread(o, |d| d.subviews.clone()) {
        if class_name(class_of(c)) == "NSVisualEffectView" && !items.iter().any(|&i| get(i, "view") == c) {
            remove_from_superview(c);
        }
    }
    put(o, "tabItems", ar(foundation::new_array(items)));
    vwrite(o, |d| d.box_type = plain as u64);
}

// NSTabViewController ------------------------------------------------

fn tc_view(o: Id) -> Id {
    match get(o, "tabView") {
        0 => {
            let v = ar(new_view("NSTabView", Rect { x: 0.0, y: 0.0, w: 450.0, h: 300.0 }));
            vwrite(v, |d| {
                d.delegate = o;
                d.box_type = 1;
            });
            put(o, "tabView", v);
            v
        }
        v => v,
    }
}
extern "sysv64" fn tc_tab_view(o: Id, _s: Sel) -> Id {
    tc_view(o)
}
slot!(_tc_get, tc_set_tab_view, "tabView");
extern "sysv64" fn tc_load(o: Id, _s: Sel) {
    let v = tc_view(o);
    vwrite(v, |d| {
        d.box_type = 1;
        d.delegate = o;
    });
    send1(o, sel!("setView:"), v);
    let start = any_index(o);
    tb_show(v, start);
}
fn any_index(o: Id) -> i64 {
    match get(o, "startTab") {
        0 => 0,
        n => send_i64_0(n, sel!("integerValue")),
    }
}
extern "sysv64" fn tc_items(o: Id, s: Sel) -> Id {
    tb_items(tc_view(o), s)
}
extern "sysv64" fn tc_set_items(o: Id, s: Sel, v: Id) {
    if is_kind(v, "NSTabViewItem") {
        return tc_add(o, s, v);
    }
    let t = tc_view(o);
    put(t, "tabItems", ar(foundation::new_array(&foundation::array_items(v))));
    // storyboards fill in the tabs after the window already shows the controller
    if vread(t, |d| d.window) != 0 {
        tb_show(t, any_index(o));
        let w = vread(t, |d| d.window);
        if get(w, "contentVC") == o {
            tab_toolbar(w, o);
        }
    }
}
extern "sysv64" fn tc_add(o: Id, s: Sel, it: Id) {
    tb_add(tc_view(o), s, it)
}
extern "sysv64" fn tc_index(o: Id, _s: Sel) -> i64 {
    vread(tc_view(o), |d| d.selected)
}
extern "sysv64" fn tc_select(o: Id, _s: Sel, i: i64) {
    let t = tc_view(o);
    let cur = vread(t, |d| d.selected);
    if cur == i && vread(t, |d| !d.subviews.is_empty()) {
        return;
    }
    let items = tabs(t);
    let vc = |i: i64| items.get(i.max(0) as usize).map_or(0, |&x| get(x, "viewController"));
    let (from, to) = (vc(cur), vc(i));
    put(o, "startTab", foundation::num_ar(foundation::Num::I(i)));
    // the app may animate this itself and then calls the original
    call4(o, sel!("transitionFromViewController:toViewController:options:completionHandler:"), from, to, 0, 0);
}
extern "sysv64" fn tc_transition(o: Id, _s: Sel, _from: Id, to: Id, _opts: u64, done: usize) {
    let t = tc_view(o);
    let Some(i) = tabs(t).iter().position(|&x| get(x, "viewController") == to) else { return };
    let size = {
        let v = send0(to, sel!("view"));
        put(to, "firstSize", match get(to, "firstSize") {
            0 => {
                let f = vread(v, |d| d.frame);
                foundation::num_ar(foundation::Num::I(((f.w as i64) << 20) | f.h as i64))
            }
            n => n,
        });
        let n = send_i64_0(get(to, "firstSize"), sel!("integerValue"));
        Size { w: (n >> 20) as f64, h: (n & 0xF_FFFF) as f64 }
    };
    tb_show(t, i as i64);
    let w = vread(t, |d| d.window);
    if w != 0 && get(w, "contentVC") == o && size.w > 0.0 && size.h > 0.0 {
        w_set_content_size(w, 0, size);
    }
    tc_toolbar_state(o);
    block0(done);
}
extern "sysv64" fn tc_from_bar(o: Id, s: Sel, b: Id) {
    tc_select(o, s, vread(b, |d| d.tag));
}
extern "sysv64" fn tc_set_style(o: Id, _s: Sel, n: i64) {
    put(o, "tabStyle", foundation::num_ar(foundation::Num::I(n)));
}
fn tc_toolbar_state(o: Id) {
    let t = tc_view(o);
    let (w, cur) = vread(t, |d| (d.window, d.selected));
    for b in vread(wread(w, |d| d.toolbar_view), |d| d.subviews.clone()) {
        vwrite(b, |d| d.state = (d.tag == cur) as i64);
        repaint(b);
    }
    let title = tabs(t).get(cur.max(0) as usize).map(|&t| label_of(t)).unwrap_or_default();
    if w != 0 && !title.is_empty() {
        w_set_title(w, 0, str_ar(&title));
    }
}
/// The window got a tab view controller: show its tabs as a toolbar.
pub fn tab_toolbar(w: Id, vc: Id) {
    if !is_kind(vc, "NSTabViewController") {
        return;
    }
    let style = match get(vc, "tabStyle") {
        0 => 0,
        n => send_i64_0(n, sel!("integerValue")),
    };
    let t = tc_view(vc);
    if style != 2 {
        if style < 2 {
            vwrite(t, |d| d.box_type = 0);
            tb_show(t, vread(t, |d| d.selected));
        }
        return;
    }
    let bar = ar(create_instance(host_class("NSToolbar"), 0));
    let space = || {
        let i = ar(create_instance(host_class("NSToolbarItem"), 0));
        put(i, "identifier", str_ar("NSToolbarFlexibleSpaceItemIdentifier"));
        i
    };
    let mut items = vec![space()];
    let widths: Vec<f64> = tabs(t).into_iter().map(|it| win::measure(&label_of(it), 11.0, false, false).0).collect();
    let room = content_size(w).0 - 24.0 - 8.0 * widths.len() as f64;
    let pad = ((room - widths.iter().sum::<f64>()) / widths.len().max(1) as f64).clamp(4.0, 18.0);
    for (i, it) in tabs(t).into_iter().enumerate() {
        let label = label_of(it);
        let b = ar(new_view("NSButton", Rect { x: 0.0, y: 0.0, w: (widths[i] + pad).max(48.0), h: 46.0 }));
        let img = retain(get(it, "image"));
        vwrite(b, |d| {
            d.text = label;
            d.font = Some(FontSpec { size: 11.0, bold: false, mono: false });
            d.bordered = false;
            d.img_pos = 5;
            d.image = img;
            d.tag = i as i64;
            d.target = vc;
            d.action = sel!("_machdockTabItem:");
        });
        let x = ar(create_instance(host_class("NSToolbarItem"), 0));
        put(x, "identifier", get(it, "identifier"));
        put(x, "view", b);
        items.push(x);
    }
    items.push(space());
    put(bar, "items", ar(foundation::new_array(&items)));
    send1(w, sel!("setToolbar:"), bar);
    tc_toolbar_state(vc);
    if let Some(&it) = tabs(t).get(vread(t, |d| d.selected).max(0) as usize) {
        fit_window(t, it);
    }
}

// ---------------------------------------------------------------- popovers

struct Pop {
    vc: Id,
    win: Id,
    behavior: i64,
    size: Size,
    delegate: Id,
    shown: bool,
}
fn pop<R: Default>(o: Id, f: impl FnOnce(&mut Pop) -> R) -> R {
    if o != 0 && any(o, |_: &mut Pop| ()).is_none() {
        set_any(o, Pop { vc: 0, win: 0, behavior: 0, size: Size::default(), delegate: 0, shown: false });
    }
    any(o, f).unwrap_or_default()
}
/// Popovers on screen (retained).
static POPS: Mutex<Vec<Id>> = Mutex::new(Vec::new());
fn pops() -> Vec<Id> {
    POPS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Popover shown in window `w`.
pub fn popover_of(w: Id) -> Id {
    pops().into_iter().find(|&p| pop(p, |p| p.win) == w).unwrap_or(0)
}
extern "sysv64" fn po_set_vc(o: Id, _s: Sel, c: Id) {
    put(o, "contentVC", c);
    pop(o, |p| p.vc = c);
}
extern "sysv64" fn po_vc(o: Id, _s: Sel) -> Id {
    pop(o, |p| p.vc)
}
extern "sysv64" fn po_set_behavior(o: Id, _s: Sel, b: i64) {
    pop(o, |p| p.behavior = b)
}
extern "sysv64" fn po_behavior(o: Id, _s: Sel) -> i64 {
    pop(o, |p| p.behavior)
}
extern "sysv64" fn po_set_size(o: Id, _s: Sel, z: Size) {
    let w = pop(o, |p| {
        p.size = z;
        if p.shown { p.win } else { 0 }
    });
    if w != 0 {
        w_set_content_size(w, 0, z);
    }
}
extern "sysv64" fn po_size(o: Id, _s: Sel) -> Size {
    pop(o, |p| p.size)
}
extern "sysv64" fn po_set_delegate(o: Id, _s: Sel, d: Id) {
    pop(o, |p| p.delegate = d)
}
extern "sysv64" fn po_delegate(o: Id, _s: Sel) -> Id {
    pop(o, |p| p.delegate)
}
extern "sysv64" fn po_shown(o: Id, _s: Sel) -> i8 {
    pop(o, |p| p.shown) as i8
}
extern "sysv64" fn po_show(o: Id, _s: Sel, r: Rect, v: Id, edge: u64) {
    let (vc, shown, size) = pop(o, |p| (p.vc, p.shown, p.size));
    if vc == 0 || shown {
        return;
    }
    let view = send0(vc, sel!("view"));
    let f = vread(view, |d| d.frame);
    let z = if size.w > 0.0 && size.h > 0.0 { size } else { Size { w: f.w, h: f.h } };
    // anchor in screen coordinates
    let owner = vread(v, |d| d.window);
    let (sw, sh, work) = win::screen_rects();
    let a = if owner != 0 {
        let wf = wread(owner, |d| d.frame);
        let (p, q) = (view_to_window(v, Point { x: r.x, y: r.y }), view_to_window(v, Point { x: r.x + r.w, y: r.y + r.h }));
        Rect { x: wf.x + p.x.min(q.x), y: wf.y + p.y.min(q.y), w: (q.x - p.x).abs(), h: (q.y - p.y).abs() }
    } else {
        // SAFETY: plain query.
        let c = unsafe {
            let mut p: POINT = std::mem::zeroed();
            GetCursorPos(&mut p);
            p
        };
        let s = win::scale_of(0);
        Rect { x: c.x as f64 / s, y: sh - c.y as f64 / s, w: 0.0, h: 0.0 }
    };
    let _ = sw;
    let (mut x, mut y) = match edge {
        0 => (a.x - z.w - 6.0, a.y + (a.h - z.h) / 2.0),
        2 => (a.x + a.w + 6.0, a.y + (a.h - z.h) / 2.0),
        1 => (a.x + (a.w - z.w) / 2.0, a.y - z.h - 6.0),
        _ => (a.x + (a.w - z.w) / 2.0, a.y + a.h + 6.0),
    };
    x = x.clamp(work[0] + 6.0, (work[0] + work[2] - z.w - 6.0).max(work[0] + 6.0));
    y = y.clamp(work[1] + 6.0, (work[1] + work[3] - z.h - 6.0).max(work[1] + 6.0));
    let frame = Rect { x, y, w: z.w, h: z.h };
    let mut w = pop(o, |p| p.win);
    if w == 0 {
        w = more::w_init_content_msg(send0(host_class("NSWindow"), sel!("alloc")), frame, 0);
        pop(o, |p| p.win = w);
    }
    let hw = wread(w, |d| d.hwnd);
    let round: u32 = 2;
    // SAFETY: own top-level window; rounded corners and owner of the popover.
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h(hw), 33, &raw const round as *const _, 4);
        if owner != 0 {
            SetWindowLongPtrW(h(hw), GWLP_HWNDPARENT, wread(owner, |d| d.hwnd) as isize);
        }
        let ex = GetWindowLongPtrW(h(hw), GWL_EXSTYLE);
        SetWindowLongPtrW(h(hw), GWL_EXSTYLE, (ex & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize | WS_EX_TOPMOST as isize);
        SetWindowPos(h(hw), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    retain(o);
    POPS.lock().unwrap_or_else(|e| e.into_inner()).push(o);
    pop(o, |p| p.shown = true);
    note(o, sel!("popoverWillShow:"), "NSPopoverWillShowNotification");
    send1(w, sel!("setContentViewController:"), vc);
    let old = wwrite(w, |d| {
        let old = Size { w: d.frame.w, h: d.frame.h };
        d.frame = frame;
        old
    });
    place_window(w);
    sync_content(w, old);
    show_window(w, true);
    note(o, sel!("popoverDidShow:"), "NSPopoverDidShowNotification");
}
fn note(o: Id, s: Sel, name: &str) {
    notify(pop(o, |p| p.delegate), s, name, o);
}
pub fn pop_close(o: Id) {
    if !pop(o, |p| std::mem::replace(&mut p.shown, false)) {
        return;
    }
    let w = pop(o, |p| p.win);
    note(o, sel!("popoverWillClose:"), "NSPopoverWillCloseNotification");
    hide_window(w);
    note(o, sel!("popoverDidClose:"), "NSPopoverDidCloseNotification");
    POPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|&p| p != o);
    autorelease(o);
}
extern "sysv64" fn po_close(o: Id, _s: Sel) {
    pop_close(o)
}
extern "sysv64" fn po_perform_close(o: Id, _s: Sel, _x: Id) {
    let d = pop(o, |p| p.delegate);
    if !responds(d, sel!("popoverShouldClose:")) || send_bool1(d, sel!("popoverShouldClose:"), o) {
        pop_close(o);
    }
}
extern "sysv64" fn none3(_c: Id, _s: Sel, _a: usize, _n: usize) -> Id {
    0
}
/// A window lost the focus: transient popovers go away.
pub fn deactivated(w: Id) {
    let p = popover_of(w);
    if p != 0 && pop(p, |p| p.behavior) != 0 && !swiftui::holding() {
        let hw = wread(w, |d| d.hwnd);
        // SAFETY: own window; closed after the current message.
        unsafe { PostMessageW(h(hw), win::WM_CLOSE, 0, 0) };
    }
}
fn show_popover(vc: Id, r: Rect, v: Id, edge: u64, behavior: i64) {
    let p = ar(create_instance(host_class("NSPopover"), 0));
    po_set_vc(p, 0, vc);
    pop(p, |p| p.behavior = behavior);
    po_show(p, 0, r, v, edge);
}

// ---------------------------------------------------------------- segues and presented controllers

pub struct SegueInfo {
    pub kind: String,
    pub edge: u64,
    pub behavior: i64,
}
slot!(sg_controller, _sg_put, "controller");
extern "sysv64" fn sg_set_controller(o: Id, _s: Sel, c: Id) {
    put(o, "controller", c);
    if c != 0 {
        let mut v = foundation::array_items(get(c, "segues"));
        v.push(o);
        put(c, "segues", ar(foundation::new_array(&v)));
    }
}
slot!(sg_storyboard, sg_set_storyboard, "storyboard");
slot!(sg_anchor, sg_set_anchor, "anchor");
slot!(sg_container, sg_set_container, "container");
/// Fills the container views of a controller whose view was just loaded.
pub fn embed_segues(vc: Id) {
    for t in foundation::array_items(get(vc, "segues")) {
        if any(t, |i: &mut SegueInfo| i.kind.contains("Embed")).unwrap_or(false) {
            sg_perform(t, 0, vc);
        }
    }
}
extern "sysv64" fn sg_perform(o: Id, _s: Sel, sender: Id) {
    let src = get(o, "controller");
    let id = get(o, "identifier");
    if responds(src, sel!("shouldPerformSegueWithIdentifier:sender:")) && send2(src, sel!("shouldPerformSegueWithIdentifier:sender:"), id, sender) & 0xFF == 0 {
        return;
    }
    let dest = send1(get(o, "storyboard"), sel!("instantiateControllerWithIdentifier:"), get(o, "dest"));
    if dest == 0 {
        return;
    }
    let seg = ar(create_instance(host_class("NSStoryboardSegue"), 0));
    put(seg, "identifier", id);
    put(seg, "source", src);
    put(seg, "destination", dest);
    if responds(src, sel!("prepareForSegue:sender:")) {
        send2(src, sel!("prepareForSegue:sender:"), seg, sender);
    }
    let Some((kind, edge, behavior)) = any(o, |i: &mut SegueInfo| (i.kind.clone(), i.edge, i.behavior)) else { return };
    if kind.contains("Popover") {
        let anchor = match get(o, "anchor") {
            0 => sender,
            a => a,
        };
        let f = vread(anchor, |d| d.frame);
        return show_popover(dest, Rect { x: 0.0, y: 0.0, w: f.w, h: f.h }, anchor, edge, behavior);
    }
    if kind.contains("Embed") {
        let host = get(o, "container");
        let v = send0(dest, sel!("view"));
        if host != 0 && v != 0 {
            send1(src, sel!("addChildViewController:"), dest);
            let mut f = vread(host, |d| d.frame);
            // the archived container can be lower than its content, which constraints would widen
            let more_h = vread(v, |d| d.frame.h) - f.h;
            let (root, up) = (vread(host, |d| d.superview), f.y + f.h - 10.0);
            if more_h > 1.0 && root != 0 && vread(root, |d| d.superview) == 0 {
                for c in vread(root, |d| d.subviews.clone()).into_iter().filter(|&c| c != host) {
                    vwrite(c, |d| if d.frame.y >= up { d.frame.y += more_h });
                }
                f.h += more_h;
                vwrite(root, |d| d.frame.h += more_h);
                vwrite(host, |d| d.frame = f);
            }
            add_subview(host, v);
            vwrite(v, |d| d.autoresize |= 18);
            set_view_frame(v, Rect { x: 0.0, y: 0.0, w: f.w, h: f.h });
        }
        return;
    }
    if is_kind(dest, "NSWindowController") {
        send1(dest, sel!("showWindow:"), sender);
        retain(dest);
    } else {
        present(dest, src);
    }
}
extern "sysv64" fn vc_perform(o: Id, _s: Sel, id: Id, sender: Id) {
    let n = nsstr(id);
    if let Some(t) = foundation::array_items(get(o, "segues")).into_iter().find(|&t| nsstr(get(t, "identifier")) == n) {
        sg_perform(t, 0, sender);
    }
}
slot!(se_source, _se_set_source, "source");
slot!(se_dest, _se_set_dest, "destination");
/// Shows a view controller in a window of its own.
fn present(vc: Id, _by: Id) {
    let w = send1(host_class("NSWindow"), sel!("windowWithContentViewController:"), vc);
    retain(w);
    w_center(w, 0);
    show_window(w, true);
}
extern "sysv64" fn vc_present(o: Id, _s: Sel, vc: Id) {
    present(vc, o)
}
extern "sysv64" fn vc_present_popover(_o: Id, _s: Sel, vc: Id, r: Rect, v: Id, edge: u64, behavior: i64) {
    show_popover(vc, r, v, edge, behavior)
}
extern "sysv64" fn vc_dismiss(o: Id, _s: Sel, _x: Id) {
    if let Some(p) = pops().into_iter().find(|&p| pop(p, |p| p.vc) == o) {
        return pop_close(p);
    }
    for w in app(|a| a.windows.clone()) {
        if get(w, "contentVC") == o {
            return hide_window(w);
        }
    }
}
extern "sysv64" fn vc_transition(_o: Id, _s: Sel, from: Id, to: Id, _opts: u64, done: usize) {
    let (a, b) = (send0(from, sel!("view")), send0(to, sel!("view")));
    let (p, f) = vread(a, |d| (d.superview, d.frame));
    if p != 0 {
        add_subview(p, b);
        set_view_frame(b, f);
        remove_from_superview(a);
    }
    block0(done);
}
extern "sysv64" fn vc_insert_child(o: Id, _s: Sel, c: Id, _i: i64) {
    send1(o, sel!("addChildViewController:"), c);
}
extern "sysv64" fn vc_pref_size(o: Id, _s: Sel) -> Size {
    more::preferred_size(o).unwrap_or_else(|| vread(send0(o, sel!("view")), |d| Size { w: d.frame.w, h: d.frame.h }))
}

// ---------------------------------------------------------------- gestures

#[derive(Default, Clone)]
struct Gesture {
    target: Id,
    action: Sel,
    state: i64,
    view: Id,
    delegate: Id,
    start: Point,
    at: Point,
    clicks: i64,
    enabled: bool,
    since: Option<std::time::Instant>,
    speed: Point,
}
fn ges<R: Default>(o: Id, f: impl FnOnce(&mut Gesture) -> R) -> R {
    if any(o, |_: &mut Gesture| ()).is_none() {
        set_any(o, Gesture { clicks: 1, enabled: true, ..Default::default() });
    }
    any(o, f).unwrap_or_default()
}
pub fn has_gestures(v: Id) -> bool {
    !foundation::array_items(get(v, "gestures")).is_empty()
}
extern "sysv64" fn v_add_gesture(o: Id, _s: Sel, g: Id) {
    let mut v = foundation::array_items(get(o, "gestures"));
    v.push(g);
    put(o, "gestures", ar(foundation::new_array(&v)));
    ges(g, |g| g.view = o);
    let w = vread(o, |d| d.window);
    if w != 0 && vread(o, |d| d.hwnd) == 0 {
        attach_tree(o, w);
        relayout(w);
    }
}
extern "sysv64" fn v_remove_gesture(o: Id, _s: Sel, g: Id) {
    let v: Vec<Id> = foundation::array_items(get(o, "gestures")).into_iter().filter(|&x| x != g).collect();
    put(o, "gestures", ar(foundation::new_array(&v)));
}
extern "sysv64" fn v_gestures(o: Id, _s: Sel) -> Id {
    ar(foundation::new_array(&foundation::array_items(get(o, "gestures"))))
}
fn gesture(v: Id, phase: u8, p: Point) {
    static LAST: Mutex<Option<(Id, std::time::Instant, i64)>> = Mutex::new(None);
    let list = foundation::array_items(get(v, "gestures"));
    if list.is_empty() {
        return;
    }
    let clicks = {
        let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if phase == 0 {
            let n = match *l {
                Some((o, t, n)) if o == v && t.elapsed().as_millis() < 500 => n + 1,
                _ => 1,
            };
            *l = Some((v, std::time::Instant::now(), n));
        }
        l.map_or(1, |l| l.2)
    };
    for g in list {
        if !ges(g, |g| g.enabled) {
            continue;
        }
        let fire = |state: i64| {
            let (t, a) = ges(g, |g| {
                g.state = state;
                (g.target, g.action)
            });
            if a != 0 {
                send1(t, a, g);
            }
        };
        if phase == 0 {
            ges(g, |g| {
                (g.start, g.at, g.state, g.since, g.speed) = (p, p, 0, Some(std::time::Instant::now()), Point::default())
            });
        }
        let (start, last, state, since, want) = ges(g, |g| (g.start, g.at, g.state, g.since, g.clicks));
        let moved = (p.x - start.x).hypot(p.y - start.y) > 3.0;
        if is_kind(g, "NSClickGestureRecognizer") {
            if phase == 2 && !moved && clicks == want.max(1) {
                ges(g, |g| g.at = p);
                fire(3);
            }
        } else if is_kind(g, "NSPanGestureRecognizer") && phase > 0 {
            if phase == 1 {
                let dt = since.map_or(0.01, |t| t.elapsed().as_secs_f64()).max(0.001);
                ges(g, |g| {
                    g.at = p;
                    g.since = Some(std::time::Instant::now());
                    g.speed = Point { x: (p.x - last.x) / dt, y: (p.y - last.y) / dt };
                });
                if state == 0 && moved {
                    fire(1);
                } else if state != 0 {
                    fire(2);
                }
            } else if state != 0 {
                fire(3);
                ges(g, |g| g.state = 0);
            }
        }
    }
}
extern "sysv64" fn g_init(o: Id, _s: Sel, t: Id, a: Sel) -> Id {
    ges(o, |g| {
        g.target = t;
        g.action = a;
    });
    o
}
extern "sysv64" fn g_state(o: Id, _s: Sel) -> i64 {
    ges(o, |g| g.state)
}
extern "sysv64" fn g_set_state(o: Id, _s: Sel, n: i64) {
    ges(o, |g| g.state = n)
}
extern "sysv64" fn g_view(o: Id, _s: Sel) -> Id {
    ges(o, |g| g.view)
}
extern "sysv64" fn g_delegate(o: Id, _s: Sel) -> Id {
    ges(o, |g| g.delegate)
}
extern "sysv64" fn g_set_delegate(o: Id, _s: Sel, d: Id) {
    ges(o, |g| g.delegate = d)
}
extern "sysv64" fn g_set_target(o: Id, _s: Sel, d: Id) {
    ges(o, |g| g.target = d)
}
extern "sysv64" fn g_set_action(o: Id, _s: Sel, a: Sel) {
    ges(o, |g| g.action = a)
}
extern "sysv64" fn g_set_clicks(o: Id, _s: Sel, n: i64) {
    ges(o, |g| g.clicks = n)
}
extern "sysv64" fn g_set_enabled(o: Id, _s: Sel, b: u64) {
    ges(o, |g| g.enabled = on(b))
}
extern "sysv64" fn g_enabled(o: Id, _s: Sel) -> i8 {
    ges(o, |g| g.enabled) as i8
}
extern "sysv64" fn g_location(o: Id, _s: Sel, v: Id) -> Point {
    let (p, own) = ges(o, |g| (g.at, g.view));
    if v == own || v == 0 { p } else { window_to_view(v, view_to_window(own, p)) }
}
extern "sysv64" fn g_translation(o: Id, _s: Sel, _v: Id) -> Point {
    ges(o, |g| Point { x: g.at.x - g.start.x, y: g.at.y - g.start.y })
}
extern "sysv64" fn g_set_translation(o: Id, _s: Sel, p: Point, _v: Id) {
    ges(o, |g| g.start = Point { x: g.at.x - p.x, y: g.at.y - p.y })
}
extern "sysv64" fn g_velocity(o: Id, _s: Sel, _v: Id) -> Point {
    ges(o, |g| g.speed)
}
extern "sysv64" fn fzero(_o: Id, _s: Sel) -> f64 {
    0.0
}

// ---------------------------------------------------------------- layout constraints

#[derive(Clone, Copy, Default)]
pub struct Constraint {
    pub a: Id,
    pub at_a: i64,
    pub b: Id,
    pub at_b: i64,
    pub mul: f64,
    pub c: f64,
    /// -1 at most, 0 equal, 1 at least
    pub rel: i64,
    pub active: bool,
    pub prio: f32,
    /// Made by the program (not by an interface file).
    pub code: bool,
}
static ACTIVE: Mutex<Vec<Id>> = Mutex::new(Vec::new());
fn con<R: Default>(o: Id, f: impl FnOnce(&mut Constraint) -> R) -> R {
    if o != 0 && any(o, |_: &mut Constraint| ()).is_none() {
        set_any(o, Constraint { mul: 1.0, prio: 1000.0, ..Default::default() });
    }
    any(o, f).unwrap_or_default()
}
fn new_con(c: Constraint) -> Id {
    let o = ar(create_instance(host_class("NSLayoutConstraint"), 0));
    set_any(o, Constraint { prio: 1000.0, code: true, ..c });
    o
}
fn active() -> Vec<Id> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Active constraints made by code.
pub fn code_constraints() -> Vec<Constraint> {
    active().into_iter().map(|x| con(x, |c| *c)).filter(|c| c.code).collect()
}
/// All active ones with the views they join.
pub fn active_constraints() -> Vec<(Id, Id, Id)> {
    active().into_iter().map(|x| con(x, |c| (x, c.a, c.b))).collect()
}
pub fn drop_constraints(gone: impl Fn(Id, Id) -> bool) {
    if ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        return;
    }
    for (x, a, b) in active_constraints() {
        if gone(a, b) {
            con(x, |c| c.active = false);
            ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).retain(|&y| y != x);
            release(x);
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub fn code_constraint(a: Id, at_a: i64, rel: i64, b: Id, at_b: i64, mul: f64, c: f64, prio: f32) -> Id {
    let o = new_con(Constraint { a, at_a, b, at_b, mul, c, rel, ..Default::default() });
    con(o, |c| c.prio = prio);
    o
}
/// Constraint of an interface file. The frames stored there are final already, so it only
/// takes effect once the program changes it.
pub fn loaded_constraint(a: Id, at_a: i64, rel: i64, b: Id, at_b: i64, mul: f64, c: f64, prio: f32) -> Id {
    let o = new_con(Constraint { a, at_a, b, at_b, mul, c, rel, ..Default::default() });
    con(o, |c| {
        c.prio = prio;
        c.code = false;
    });
    o
}
pub fn join(o: Id, a: Id, b: Id) {
    con(o, |c| (c.a, c.b) = (a, b));
}
extern "sysv64" fn lc_make(_c: usize, _s: Sel, a: Id, at_a: i64, rel: i64, b: Id, at_b: i64, mul: f64, c: f64) -> Id {
    new_con(Constraint { a, at_a, b, at_b, mul, c, rel, ..Default::default() })
}
/// Constraints between views that place themselves go to the solver, others are applied at once.
fn changed_con(o: Id) {
    autolayout::touch();
    let (a, b, code) = con(o, |c| (c.a, c.b, c.code));
    if !(code && [a, b].iter().any(|v| *v != 0 && (!is_view(*v) || autolayout::is_auto(*v)))) {
        apply(o);
    }
}
fn activate(o: Id, yes: bool) {
    if con(o, |c| std::mem::replace(&mut c.active, yes)) == yes {
        return;
    }
    let mut g = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if yes {
        g.push(o);
        drop(g);
        retain(o);
        changed_con(o);
    } else {
        autolayout::touch();
        g.retain(|&x| x != o);
        drop(g);
        autorelease(o);
    }
}
extern "sysv64" fn lc_activate(_c: usize, _s: Sel, v: Id) {
    for c in foundation::array_items(v) {
        activate(c, true);
    }
}
extern "sysv64" fn lc_deactivate(_c: usize, _s: Sel, v: Id) {
    for c in foundation::array_items(v) {
        activate(c, false);
    }
}
extern "sysv64" fn lc_set_active(o: Id, _s: Sel, b: u64) {
    activate(o, on(b))
}
extern "sysv64" fn lc_active(o: Id, _s: Sel) -> i8 {
    con(o, |c| c.active) as i8
}
extern "sysv64" fn lc_const(o: Id, _s: Sel) -> f64 {
    con(o, |c| c.c)
}
extern "sysv64" fn lc_set_const(o: Id, _s: Sel, v: f64) {
    con(o, |c| c.c = v);
    if con(o, |c| c.active) {
        changed_con(o);
    }
}
extern "sysv64" fn lc_set_prio(o: Id, _s: Sel, v: f32) {
    con(o, |c| c.prio = v);
    autolayout::touch();
}
extern "sysv64" fn lc_first(o: Id, _s: Sel) -> Id {
    con(o, |c| c.a)
}
extern "sysv64" fn lc_second(o: Id, _s: Sel) -> Id {
    con(o, |c| c.b)
}
extern "sysv64" fn lc_at_a(o: Id, _s: Sel) -> i64 {
    con(o, |c| c.at_a)
}
extern "sysv64" fn lc_at_b(o: Id, _s: Sel) -> i64 {
    con(o, |c| c.at_b)
}
extern "sysv64" fn lc_rel(o: Id, _s: Sel) -> i64 {
    con(o, |c| c.rel)
}
extern "sysv64" fn lc_mul(o: Id, _s: Sel) -> f64 {
    con(o, |c| c.mul)
}
extern "sysv64" fn lc_prio(o: Id, _s: Sel) -> f32 {
    con(o, |c| c.prio)
}
/// Applies every active equality that places the first view of `o` inside its superview.
fn apply(o: Id) {
    let v = con(o, |c| c.a);
    if v == 0 || !is_view(v) {
        return;
    }
    let (p, f) = vread(v, |d| (d.superview, d.frame));
    let (pf, flipped) = vread(p, |d| (d.frame, d.flipped));
    if p == 0 {
        return;
    }
    let all: Vec<Constraint> = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone().into_iter().map(|x| con(x, |c| *c)).collect();
    // edges from the left / top of the superview
    let edge = |b: Id, at: i64| -> Option<f64> {
        let (x, y, w, hh) = if b == p {
            (0.0, 0.0, pf.w, pf.h)
        } else if b != 0 && is_view(b) && vread(b, |d| d.superview) == p {
            let g = vread(b, |d| d.frame);
            (g.x, if flipped { g.y } else { pf.h - g.y - g.h }, g.w, g.h)
        } else if b == 0 {
            return Some(0.0);
        } else {
            return None;
        };
        Some(match at {
            1 | 5 => x,
            2 | 6 => x + w,
            3 => y,
            4 | 11 | 12 => y + hh,
            7 => w,
            8 => hh,
            9 => x + w / 2.0,
            10 => y + hh / 2.0,
            _ => return None,
        })
    };
    let (mut l, mut r, mut t, mut b, mut w, mut hh, mut cx, mut cy) = (None, None, None, None, None, None, None, None);
    for c in all {
        if c.rel != 0 {
            continue;
        }
        let (at, val) = if c.a == v {
            let Some(e) = edge(c.b, c.at_b) else { continue };
            (c.at_a, e * c.mul + c.c)
        } else if c.b == v && c.a == p {
            let Some(e) = edge(p, c.at_a) else { continue };
            (c.at_b, (e - c.c) / if c.mul == 0.0 { 1.0 } else { c.mul })
        } else {
            continue;
        };
        *match at {
            1 | 5 => &mut l,
            2 | 6 => &mut r,
            3 => &mut t,
            4 | 11 | 12 => &mut b,
            7 => &mut w,
            8 => &mut hh,
            9 => &mut cx,
            10 => &mut cy,
            _ => continue,
        } = Some(val);
    }
    let axis = |lo: Option<f64>, hi: Option<f64>, len: Option<f64>, mid: Option<f64>, at: f64, old: f64| -> (f64, f64, u64) {
        match (lo, hi, len, mid) {
            (Some(a), Some(b), ..) => (a, (b - a).max(0.0), 2),
            (Some(a), _, n, _) => (a, n.unwrap_or(old), 4),
            (_, Some(b), n, _) => (b - n.unwrap_or(old), n.unwrap_or(old), 1),
            (_, _, n, Some(m)) => (m - n.unwrap_or(old) / 2.0, n.unwrap_or(old), 5),
            (_, _, Some(n), _) => (at, n, 0),
            _ => (at, old, 0),
        }
    };
    let top = if flipped { f.y } else { pf.h - f.y - f.h };
    let (x, nw, mx) = axis(l, r, w, cx, f.x, f.w);
    let (y, nh, my) = axis(t, b, hh, cy, top, f.h);
    // the vertical margins count from the bottom: "top fixed" = flexible lower margin
    let my = match my {
        2 => 16,
        4 => 8,
        1 => 32,
        5 => 40,
        _ => 0,
    };
    vwrite(v, |d| d.autoresize = mx | my);
    let n = Rect { x, y: if flipped { y } else { pf.h - y - nh }, w: nw, h: nh };
    if n != f {
        set_view_frame(v, n);
    }
}
// anchors
fn anchor(v: Id, at: i64) -> Id {
    let o = ar(create_instance(host_class("NSLayoutAnchor"), 0));
    set_any(o, (v, at));
    o
}
macro_rules! anchors {
    ($($f:ident = $n:literal),*) => { $( extern "sysv64" fn $f(o: Id, _s: Sel) -> Id { anchor(o, $n) } )* };
}
anchors!(an_left = 1, an_right = 2, an_top = 3, an_bottom = 4, an_lead = 5, an_trail = 6, an_w = 7, an_h = 8, an_cx = 9, an_cy = 10, an_last = 11, an_first = 12);
fn link(o: Id, p: Id, mul: f64, c: f64, rel: i64) -> Id {
    let (a, at_a) = any(o, |x: &mut (Id, i64)| *x).unwrap_or_default();
    let (b, at_b) = any(p, |x: &mut (Id, i64)| *x).unwrap_or_default();
    new_con(Constraint { a, at_a, b, at_b, mul, c, rel, ..Default::default() })
}
macro_rules! relations {
    ($($f:ident $fc:ident $fk:ident $fm:ident $fmc:ident $fs:ident = $rel:literal),*) => { $(
        extern "sysv64" fn $f(o: Id, _s: Sel, p: Id) -> Id { link(o, p, 1.0, 0.0, $rel) }
        extern "sysv64" fn $fc(o: Id, _s: Sel, p: Id, c: f64) -> Id { link(o, p, 1.0, c, $rel) }
        extern "sysv64" fn $fk(o: Id, _s: Sel, c: f64) -> Id { link(o, 0, 1.0, c, $rel) }
        extern "sysv64" fn $fm(o: Id, _s: Sel, p: Id, m: f64) -> Id { link(o, p, m, 0.0, $rel) }
        extern "sysv64" fn $fmc(o: Id, _s: Sel, p: Id, m: f64, c: f64) -> Id { link(o, p, m, c, $rel) }
        /// The usual distance, 8 points.
        extern "sysv64" fn $fs(o: Id, _s: Sel, p: Id, m: f64) -> Id { link(o, p, 1.0, 8.0 * m, $rel) }
    )* };
}
relations!(an_eq an_eq_c an_eq_const an_eq_mul an_eq_mc an_eq_s = 0, an_ge an_ge_c an_ge_const an_ge_mul an_ge_mc an_ge_s = 1, an_le an_le_c an_le_const an_le_mul an_le_mc an_le_s = -1);

// ---------------------------------------------------------------- key-value observing (frames of views, manual changes)

pub use super::super::kvo::{changed, forget};
pub fn frame_changed(v: Id) {
    changed(v, "frame");
    changed(v, "bounds");
}

fn call4(o: Id, s: Sel, a: usize, b: usize, c: usize, d: usize) -> usize {
    if o == 0 {
        return 0;
    }
    let ir = imp_for(o, s);
    // SAFETY: method with four pointer-sized arguments.
    let f: extern "sysv64" fn(Id, Sel, usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, a, b, c, d)
}
fn block0(b: usize) {
    if b != 0 {
        // SAFETY: block literal of the guest: invoke pointer at offset 16.
        let f: extern "sysv64" fn(usize) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b);
    }
}
fn block1(b: usize, x: usize) {
    if b != 0 {
        // SAFETY: as above, one argument.
        let f: extern "sysv64" fn(usize, usize) = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        f(b, x);
    }
}

// ---------------------------------------------------------------- animation context (changes take effect at once)

extern "sysv64" fn ac_current(_c: usize, _s: Sel) -> Id {
    shared("NSAnimationContext", || create_instance(host_class("NSAnimationContext"), 0))
}
extern "sysv64" fn ac_run(c: usize, s: Sel, b: usize, done: usize) {
    block1(b, ac_current(c, s));
    block0(done);
}
extern "sysv64" fn ac_run1(c: usize, s: Sel, b: usize) {
    block1(b, ac_current(c, s));
}

// ---------------------------------------------------------------- numbers as text

struct NumFmt {
    min: i64,
    max: i64,
    group: bool,
    style: i64,
    prefix: String,
    suffix: String,
    point: String,
}
fn nf<R: Default>(o: Id, f: impl FnOnce(&mut NumFmt) -> R) -> R {
    if any(o, |_: &mut NumFmt| ()).is_none() {
        let point = nsstr(send0(send0(host_class("NSLocale"), sel!("currentLocale")), sel!("decimalSeparator")));
        set_any(o, NumFmt { min: 0, max: 0, group: false, style: 0, prefix: String::new(), suffix: String::new(), point });
    }
    any(o, f).unwrap_or_default()
}
extern "sysv64" fn nf_init(o: Id, _s: Sel) -> Id {
    nf(o, |_| ());
    o
}
pub fn format_number(v: f64, min: usize, max: usize, group: bool, point: &str) -> String {
    let mut s = format!("{:.*}", max.max(min), v.abs());
    if let Some(dot) = s.find('.') {
        while s.ends_with('0') && s.len() - dot - 1 > min {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let sep = if point == "," { '.' } else { ',' };
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if group && i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out += if point.is_empty() { "." } else { point };
        out += frac;
    }
    if v < 0.0 && out.chars().any(|c| ('1'..='9').contains(&c)) { format!("-{out}") } else { out }
}
extern "sysv64" fn nf_string(o: Id, _s: Sel, n: Id) -> Id {
    if n == 0 {
        return 0;
    }
    let v = send_f64_0(n, sel!("doubleValue"));
    str_ar(&nf(o, |f| {
        let v = if f.style == 3 { v * 100.0 } else { v };
        let body = format_number(v, f.min.clamp(0, 20) as usize, f.max.clamp(0, 20) as usize, f.group, &f.point);
        format!("{}{body}{}{}", f.prefix, if f.style == 3 { " %" } else { "" }, f.suffix)
    }))
}
extern "sysv64" fn nf_number(o: Id, _s: Sel, t: Id) -> Id {
    let p = nf(o, |f| f.point.clone());
    let t = nsstr(t);
    let t = if p == "," { t.replace('.', "").replace(',', ".") } else { t.replace(',', "") };
    t.trim().parse::<f64>().map_or(0, |v| foundation::num_ar(foundation::Num::D(v)))
}
extern "sysv64" fn nf_set_min(o: Id, _s: Sel, n: i64) {
    nf(o, |f| {
        f.min = n;
        f.max = f.max.max(n)
    })
}
extern "sysv64" fn nf_set_max(o: Id, _s: Sel, n: i64) {
    nf(o, |f| {
        f.max = n;
        f.min = f.min.min(n)
    })
}
extern "sysv64" fn nf_set_group(o: Id, _s: Sel, b: u64) {
    nf(o, |f| f.group = on(b))
}
extern "sysv64" fn nf_set_style(o: Id, _s: Sel, n: i64) {
    nf(o, |f| {
        f.style = n;
        if n == 1 {
            f.max = 3;
            f.group = true;
        }
    })
}
extern "sysv64" fn nf_set_prefix(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    nf(o, |f| f.prefix = t)
}
extern "sysv64" fn nf_set_suffix(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    nf(o, |f| f.suffix = t)
}
extern "sysv64" fn nf_set_point(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    nf(o, |f| f.point = t)
}

// NSScanner ----------------------------------------------------------

struct Scan {
    t: Vec<char>,
    at: usize,
}
fn scan<R: Default>(o: Id, f: impl FnOnce(&mut Scan) -> R) -> R {
    any(o, |s: &mut Scan| {
        while s.t.get(s.at).is_some_and(|c| c.is_whitespace()) {
            s.at += 1;
        }
        f(s)
    })
    .unwrap_or_default()
}
extern "sysv64" fn sc_init(o: Id, _s: Sel, t: Id) -> Id {
    set_any(o, Scan { t: nsstr(t).chars().collect(), at: 0 });
    o
}
extern "sysv64" fn sc_with(c: usize, s: Sel, t: Id) -> Id {
    ar(sc_init(create_instance(c, 0), s, t))
}
fn sc_number(o: Id, frac: bool) -> Option<f64> {
    scan(o, |s| {
        let mut e = s.at;
        while s.t.get(e).is_some_and(|&c| c.is_ascii_digit() || e == s.at && (c == '-' || c == '+') || frac && c == '.') {
            e += 1;
        }
        let v = s.t[s.at..e].iter().collect::<String>().parse().ok();
        if v.is_some() {
            s.at = e;
        }
        v
    })
}
fn store<T>(p: *mut T, v: T) {
    if !p.is_null() {
        // SAFETY: optional guest out-pointer.
        unsafe { p.write_unaligned(v) };
    }
}
extern "sysv64" fn sc_int(o: Id, _s: Sel, p: *mut i32) -> i8 {
    sc_number(o, false).map(|v| store(p, v as i32)).is_some() as i8
}
extern "sysv64" fn sc_integer(o: Id, _s: Sel, p: *mut i64) -> i8 {
    sc_number(o, false).map(|v| store(p, v as i64)).is_some() as i8
}
extern "sysv64" fn sc_float(o: Id, _s: Sel, p: *mut f32) -> i8 {
    sc_number(o, true).map(|v| store(p, v as f32)).is_some() as i8
}
extern "sysv64" fn sc_double(o: Id, _s: Sel, p: *mut f64) -> i8 {
    sc_number(o, true).map(|v| store(p, v)).is_some() as i8
}
fn sc_take(o: Id, p: *mut Id, f: impl Fn(char) -> bool) -> i8 {
    let t: String = scan(o, |s| {
        let a = s.at;
        while s.t.get(s.at).is_some_and(|&c| f(c)) {
            s.at += 1;
        }
        s.t[a..s.at].iter().collect()
    });
    if !t.is_empty() {
        store(p, str_ar(&t));
    }
    !t.is_empty() as i8
}
fn in_set(set: Id, c: char) -> bool {
    send1(set, sel!("longCharacterIsMember:"), c as usize) & 0xFF != 0
}
extern "sysv64" fn sc_chars(o: Id, _s: Sel, set: Id, p: *mut Id) -> i8 {
    let all: Vec<char> = any(o, |s: &mut Scan| s.t.clone()).unwrap_or_default();
    let ok: std::collections::HashSet<char> = all.into_iter().filter(|&c| in_set(set, c)).collect();
    sc_take(o, p, |c| ok.contains(&c))
}
extern "sysv64" fn sc_until_chars(o: Id, _s: Sel, set: Id, p: *mut Id) -> i8 {
    let all: Vec<char> = any(o, |s: &mut Scan| s.t.clone()).unwrap_or_default();
    let ok: std::collections::HashSet<char> = all.into_iter().filter(|&c| !in_set(set, c)).collect();
    sc_take(o, p, |c| ok.contains(&c))
}
extern "sysv64" fn sc_string(o: Id, _s: Sel, t: Id, p: *mut Id) -> i8 {
    let want: Vec<char> = nsstr(t).chars().collect();
    let hit = scan(o, |s| {
        let hit = s.t[s.at.min(s.t.len())..].starts_with(&want);
        if hit {
            s.at += want.len();
        }
        hit
    });
    if hit {
        store(p, t);
    }
    hit as i8
}
/// Hexadecimal digits with or without "0x".
extern "sysv64" fn sc_hex(o: Id, s: Sel, p: usize) -> i8 {
    let v = scan(o, |s| {
        let mut e = s.at;
        if s.t.get(e) == Some(&'0') && matches!(s.t.get(e + 1), Some('x' | 'X')) && s.t.get(e + 2).is_some_and(|c| c.is_ascii_hexdigit()) {
            e += 2;
        }
        let a = e;
        while s.t.get(e).is_some_and(|c| c.is_ascii_hexdigit()) {
            e += 1;
        }
        if a == e {
            return None;
        }
        s.at = e;
        Some(s.t[a..e].iter().fold(0u64, |v, c| v.checked_mul(16).map_or(u64::MAX, |v| v | c.to_digit(16).unwrap_or(0) as u64)))
    });
    if let Some(v) = v {
        if sel_name(s) == "scanHexInt:" { store(p as *mut u32, v.min(u32::MAX as u64) as u32) } else { store(p as *mut u64, v) }
    }
    v.is_some() as i8
}
extern "sysv64" fn sc_place(o: Id, _s: Sel) -> u64 {
    any(o, |s: &mut Scan| s.t[..s.at.min(s.t.len())].iter().map(|c| c.len_utf16()).sum::<usize>()).unwrap_or(0) as u64
}
extern "sysv64" fn sc_set_place(o: Id, _s: Sel, n: u64) {
    any(o, |s: &mut Scan| {
        let mut units = 0;
        s.at = s.t.iter().position(|c| { let hit = units >= n as usize; units += c.len_utf16(); hit }).unwrap_or(s.t.len());
    });
}
extern "sysv64" fn sc_text(o: Id, _s: Sel) -> Id {
    str_ar(&any(o, |s: &mut Scan| s.t.iter().collect::<String>()).unwrap_or_default())
}
extern "sysv64" fn sc_until(o: Id, _s: Sel, t: Id, p: *mut Id) -> i8 {
    let want: Vec<char> = nsstr(t).chars().collect();
    let got: String = scan(o, |s| {
        let a = s.at.min(s.t.len());
        while s.at < s.t.len() && !s.t[s.at..].starts_with(&want) {
            s.at += 1;
        }
        s.t[a..s.at].iter().collect()
    });
    if got.is_empty() {
        return 0;
    }
    store(p, str_ar(&got));
    1
}
extern "sysv64" fn sc_at_end(o: Id, _s: Sel) -> i8 {
    scan(o, |s| s.at >= s.t.len()) as i8
}

// ---------------------------------------------------------------- CGEvent, event taps

#[derive(Clone, Default)]
struct CgEvent {
    kind: u32,
    loc: Point,
    flags: u64,
    /// Field → value (16.16 fields hold the real number).
    val: HashMap<u32, f64>,
}
fn cge<R: Default>(o: Id, f: impl FnOnce(&mut CgEvent) -> R) -> R {
    any(o, f).unwrap_or_default()
}
fn new_cge(e: CgEvent) -> Id {
    let o = create_instance(host_class("CGEvent"), 0);
    set_any(o, e);
    o
}
fn fixed(f: u32) -> bool {
    matches!(f, 93..=95)
}
extern "sysv64" fn ce_create(_src: Id) -> Id {
    new_cge(CgEvent { loc: cursor(), flags: key_mods(), ..Default::default() })
}
extern "sysv64" fn ce_copy(o: Id) -> Id {
    new_cge(cge(o, |e| e.clone()))
}
extern "sysv64" fn ce_wheel2(_src: Id, unit: u32, n: u32, a: i32, b: i32, _c: i32) -> Id {
    new_cge(wheel_event(a as f64, if n > 1 { b as f64 } else { 0.0 }, unit == 0))
}
extern "sysv64" fn ce_int(o: Id, f: u32) -> i64 {
    let v = cge(o, |e| e.val.get(&f).copied().unwrap_or(0.0));
    if fixed(f) { (v * 65536.0) as i64 } else { v as i64 }
}
extern "sysv64" fn ce_set_int(o: Id, f: u32, v: i64) {
    let v = if fixed(f) { v as f64 / 65536.0 } else { v as f64 };
    cge(o, |e| {
        e.val.insert(f, v);
    })
}
extern "sysv64" fn ce_f64(o: Id, f: u32) -> f64 {
    cge(o, |e| e.val.get(&f).copied().unwrap_or(0.0))
}
extern "sysv64" fn ce_set_f64(o: Id, f: u32, v: f64) {
    cge(o, |e| {
        e.val.insert(f, v);
    })
}
extern "sysv64" fn ce_flags(o: Id) -> u64 {
    cge(o, |e| e.flags)
}
extern "sysv64" fn ce_set_flags(o: Id, f: u64) {
    cge(o, |e| e.flags = f)
}
extern "sysv64" fn ce_type(o: Id) -> u32 {
    cge(o, |e| e.kind)
}
extern "sysv64" fn ce_loc(o: Id) -> Point {
    cge(o, |e| e.loc)
}
fn cursor() -> Point {
    // SAFETY: plain query.
    let p = unsafe {
        let mut p: POINT = std::mem::zeroed();
        GetCursorPos(&mut p);
        p
    };
    let s = win::scale_of(0);
    Point { x: p.x as f64 / s, y: p.y as f64 / s }
}
/// Scroll-wheel event; `points`: the deltas are pixels (continuous device) instead of notches.
// running programs ---------------------------------------------------

/// A Windows program with a window, seen as a running application.
#[derive(Clone, Default)]
struct Running {
    pid: u32,
    path: PathBuf,
}
fn program_of(pid: u32) -> PathBuf {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    // SAFETY: query-only handle, closed again; buffer length passed along.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return PathBuf::new();
        }
        let mut b = vec![0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok != 0 { PathBuf::from(String::from_utf16_lossy(&b[..n as usize])) } else { PathBuf::new() }
    }
}
unsafe extern "system" fn each_window(w: HWND, out: LPARAM) -> i32 {
    let out = &mut *(out as *mut Vec<u32>);
    if IsWindowVisible(w) != 0 && GetWindowTextLengthW(w) > 0 && GetWindow(w, GW_OWNER).is_null() {
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if !out.contains(&pid) {
            out.push(pid);
        }
    }
    1
}
fn running_app(pid: u32) -> Id {
    if pid == 0 || pid == std::process::id() {
        return send0(host_class("NSRunningApplication"), sel!("currentApplication"));
    }
    let path = program_of(pid);
    if path.as_os_str().is_empty() {
        return 0;
    }
    let o = create_instance(host_class("NSRunningApplication"), 0);
    set_any(o, Running { pid, path });
    ar(o)
}
fn ra(o: Id) -> Option<Running> {
    any(o, |r: &mut Running| r.clone())
}
slot!(v_next_key, v_set_next_key, "nextKeyView");
/// Bundle object (owned) for a folder; the same one every time.
pub fn bundle_at(path: &str) -> Id {
    static KNOWN: Mutex<Vec<(String, Id)>> = Mutex::new(Vec::new());
    let p = path.trim_end_matches('/');
    let old = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.0 == p).map(|k| k.1);
    if let Some(o) = old {
        return retain(o);
    }
    if p == foundation::bundle_path().trim_end_matches('/') {
        return retain(send0(host_class("NSBundle"), sel!("mainBundle")));
    }
    let w = found2::to_win(p);
    if p.is_empty() || !w.exists() {
        return 0;
    }
    let o = create_instance(host_class("NSBundle"), 0);
    set_any(o, foundation::BundleAt(p.to_string()));
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).push((p.to_string(), retain(o)));
    o
}
extern "sysv64" fn bu_init_path(o: Id, _s: Sel, p: Id) -> Id {
    release(o);
    bundle_at(&nsstr(p))
}
extern "sysv64" fn bu_init_url(o: Id, _s: Sel, u: Id) -> Id {
    release(o);
    bundle_at(&nsstr(send0(u, sel!("path"))))
}
extern "sysv64" fn bu_with_path(_c: usize, _s: Sel, p: Id) -> Id {
    ar(bundle_at(&nsstr(p)))
}
extern "sysv64" fn bu_with_url(_c: usize, _s: Sel, u: Id) -> Id {
    ar(bundle_at(&nsstr(send0(u, sel!("path")))))
}
extern "sysv64" fn bu_exec_url(o: Id, _s: Sel) -> Id {
    send1(host_class("NSURL"), sel!("fileURLWithPath:"), send0(o, sel!("executablePath")))
}
extern "sysv64" fn fm_display(_o: Id, _s: Sel, p: Id) -> Id {
    let p = nsstr(p);
    let n = p.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let cut = [".app", ".exe"].iter().find_map(|e| n.len().checked_sub(e.len()).filter(|&i| n.is_char_boundary(i) && n[i..].eq_ignore_ascii_case(e)));
    str_ar(&n[..cut.unwrap_or(n.len())])
}

#[repr(C)]
struct Transform3D([f64; 16]);
extern "sysv64" fn t3_rotation(angle: f64, x: f64, y: f64, z: f64) -> Transform3D {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 {
        return Transform3D([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    Transform3D([
        t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.0,
        t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.0,
        t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ])
}
/// Screen readers get no frames from Machdock; the rectangle itself is enough for the caller.
extern "sysv64" fn ax_frame(_v: Id, r: Rect) -> Rect {
    r
}

extern "sysv64" fn ws_running(_o: Id, _s: Sel) -> Id {
    let mut pids: Vec<u32> = vec![std::process::id()];
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(each_window), &raw mut pids as LPARAM) };
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut l = Vec::new();
    for p in pids {
        let a = running_app(p);
        let path = ra(a).map(|r| r.path).unwrap_or_default();
        if a != 0 && !seen.contains(&path) {
            seen.push(path);
            l.push(a);
        }
    }
    ar(foundation::new_array(&l))
}
extern "sysv64" fn ws_front(_o: Id, _s: Sel) -> Id {
    let mut pid = 0;
    // SAFETY: plain query.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    running_app(pid)
}
extern "sysv64" fn ra_with_pid(_c: usize, _s: Sel, pid: i32) -> Id {
    running_app(pid as u32)
}
extern "sysv64" fn ra_pid(o: Id, _s: Sel) -> i32 {
    ra(o).map_or(std::process::id(), |r| r.pid) as i32
}
extern "sysv64" fn ra_name(o: Id, _s: Sel) -> Id {
    match ra(o) {
        Some(r) => str_ar(&program_name(&r.path)),
        None => str_ar(&app_name()),
    }
}
extern "sysv64" fn ra_ident(o: Id, _s: Sel) -> Id {
    match ra(o) {
        Some(r) => str_ar(&format!("windows.{}", r.path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase())),
        None => foundation::info_string("CFBundleIdentifier").map_or(0, |s| str_ar(&s)),
    }
}
extern "sysv64" fn ra_url(o: Id, _s: Sel) -> Id {
    let p = ra(o).map_or_else(foundation::bundle_path, |r| r.path.to_string_lossy().into_owned());
    send1(host_class("NSURL"), sel!("fileURLWithPath:"), str_ar(&p.replace('\\', "/")))
}
extern "sysv64" fn ra_exec(o: Id, s: Sel) -> Id {
    if ra(o).is_some() {
        return ra_url(o, s);
    }
    send0(send0(host_class("NSBundle"), sel!("mainBundle")), sel!("executableURL"))
}
extern "sysv64" fn ra_icon(o: Id, _s: Sel) -> Id {
    match ra(o) {
        Some(r) => program_icon(&r.path),
        None => more::image_named("NSApplicationIcon"),
    }
}
/// Name shown for a Windows program: its file description, else its file name.
fn program_name(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}
/// Icon of a program or file as Windows shows it.
fn program_icon(p: &Path) -> Id {
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
    let o = create_instance(host_class("NSImage"), 0);
    let wp = wide(&p.to_string_lossy().replace('/', "\\"));
    // SAFETY: icon handle owned by us and destroyed after drawing it.
    unsafe {
        let mut i: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(wp.as_ptr(), 0, &mut i, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON) != 0 && !i.hIcon.is_null() {
            let n = GetSystemMetrics(SM_CXICON).max(16);
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if let Some((bmp, bits)) = more::dib(dc, n, n) {
                let old = SelectObject(dc, bmp as HGDIOBJ);
                let len = (n * n * 4) as usize;
                std::ptr::write_bytes(bits, 0, len);
                DrawIconEx(dc, 0, 0, i.hIcon, n, n, 0, std::ptr::null_mut(), 3);
                GdiFlush();
                let mut bgra = std::slice::from_raw_parts(bits, len).to_vec();
                // old icons have no alpha channel
                if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                    bgra.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[0] | p[1] | p[2] != 0).for_each(|p| p[3] = 255);
                }
                SelectObject(dc, old);
                DeleteObject(bmp as HGDIOBJ);
                more::image_add(o, car::Bitmap { w: n as usize, h: n as usize, scale: n as f64 / 32.0, bgra, gray: false });
            }
            DeleteDC(dc);
            DestroyIcon(i.hIcon);
        }
    }
    ar(o)
}
extern "sysv64" fn ws_icon(_o: Id, _s: Sel, p: Id) -> Id {
    let p = nsstr(p);
    if p.trim_end_matches('/') == foundation::bundle_path().replace('\\', "/").trim_end_matches('/') {
        return more::image_named("NSApplicationIcon");
    }
    program_icon(&found2::to_win(&p))
}
/// Program below the pointer.
fn pid_at_cursor() -> u32 {
    // SAFETY: plain queries.
    unsafe {
        let mut p: POINT = std::mem::zeroed();
        GetCursorPos(&mut p);
        let mut pid = 0;
        GetWindowThreadProcessId(WindowFromPoint(p), &mut pid);
        pid
    }
}

fn wheel_event(dy: f64, dx: f64, points: bool) -> CgEvent {
    let mut val = HashMap::new();
    val.insert(40, pid_at_cursor() as f64); // kCGEventTargetUnixProcessID
    let k = if points { 0.1 } else { 1.0 };
    for (f, v) in [(11, dy * k), (12, dx * k), (93, dy * k), (94, dx * k), (96, dy * k * 10.0), (97, dx * k * 10.0), (88, points as u8 as f64)] {
        val.insert(f, v);
    }
    CgEvent { kind: 22, loc: cursor(), flags: key_mods(), val }
}

struct Tap {
    port: Id,
    mask: u64,
    call: usize,
    user: usize,
    on: bool,
}
static TAPS: Mutex<Vec<Tap>> = Mutex::new(Vec::new());
static HOOK: AtomicUsize = AtomicUsize::new(0);
/// Parts of a wheel unit still to be sent (Windows counts in whole numbers).
static REST: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

extern "sysv64" fn tap_create(_tap: u32, _place: u32, _opts: u32, mask: u64, call: usize, user: usize) -> Id {
    let port = create_instance(host_class("CFMachPort"), 0);
    TAPS.lock().unwrap_or_else(|e| e.into_inner()).push(Tap { port, mask, call, user, on: true });
    retain(port);
    hook_update();
    port
}
extern "sysv64" fn tap_enable(port: Id, b: u64) {
    if let Some(t) = TAPS.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|t| t.port == port) {
        t.on = on(b);
    }
    hook_update();
}
extern "sysv64" fn tap_enabled(port: Id) -> u8 {
    TAPS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| t.port == port && t.on) as u8
}
extern "sysv64" fn tap_invalidate(port: Id) {
    TAPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|t| t.port != port);
    hook_update();
}
/// Installs the Windows wheel hook while the app listens to scroll events. Test runs
/// never touch the mouse of the computer they run on.
fn hook_update() {
    let want = TAPS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| t.on && t.mask & (1 << 22) != 0) && !test_mode();
    let have = HOOK.load(Ordering::SeqCst);
    // SAFETY: low-level mouse hook of this process, removed when no longer needed.
    unsafe {
        if want && have == 0 {
            let hk = SetWindowsHookExW(WH_MOUSE_LL, Some(wheel_hook), win::hinstance() as _, 0);
            HOOK.store(hk as usize, Ordering::SeqCst);
        } else if !want && have != 0 {
            UnhookWindowsHookEx(have as _);
            HOOK.store(0, Ordering::SeqCst);
        }
    }
}
unsafe extern "system" fn wheel_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 && matches!(wp as u32, 0x020A | 0x020E) {
        let m = &*(lp as *const MSLLHOOKSTRUCT);
        // events sent by the app itself (or other programs) pass through
        if m.flags & 1 == 0 {
            let n = ((m.mouseData >> 16) as u16 as i16) as f64 / 120.0;
            let e = if wp as u32 == 0x020E { wheel_event(0.0, -n, false) } else { wheel_event(n, 0.0, false) };
            if !offer(e) {
                return 1;
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}
/// Shows a scroll event to the taps. False: the app swallowed it.
fn offer(e: CgEvent) -> bool {
    let l: Vec<(usize, usize)> = TAPS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|t| t.on && t.mask & (1 << 22) != 0).map(|t| (t.call, t.user)).collect();
    let token = pool_push();
    let ev = new_cge(e);
    let mut keep = true;
    for (call, user) in l {
        // SAFETY: CGEventTapCallBack of the guest (proxy, type, event, user info).
        let f: extern "sysv64" fn(usize, u32, Id, usize) -> Id = unsafe { std::mem::transmute(call) };
        keep &= f(1, 22, ev, user) != 0;
    }
    release(ev);
    pool_pop(token);
    keep
}
extern "sysv64" fn ce_post_tap(_proxy: usize, e: Id) {
    ce_post(0, e)
}
extern "sysv64" fn ce_post(_tap: u32, e: Id) {
    let (kind, dy, dx) = cge(e, |e| {
        let get = |a: u32, b: u32, c: u32| [(a, 1.0), (b, 10.0), (c, 10.0)].into_iter().find_map(|(f, k)| e.val.get(&f).filter(|v| **v != 0.0).map(|v| v * k)).unwrap_or(0.0);
        (e.kind, get(96, 93, 11), get(97, 94, 12))
    });
    if kind != 22 {
        return;
    }
    if test_mode() {
        return out_line(&format!("[scroll] {dy:.2} {dx:.2}"));
    }
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, SendInput};
    let mut g = REST.lock().unwrap_or_else(|e| e.into_inner());
    // a notch (120 units) moves Windows programs by about 100 pixels
    let (y, x) = (g.0 + dy * 1.2, g.1 - dx * 1.2);
    *g = (y - y.trunc(), x - x.trunc());
    drop(g);
    for (n, flag) in [(y.trunc() as i32, 0x0800), (x.trunc() as i32, 0x1000)] {
        if n != 0 {
            let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: n as u32, dwFlags: flag, time: 0, dwExtraInfo: 0 } } };
            // SAFETY: one fully initialised INPUT.
            unsafe { SendInput(1, &i, std::mem::size_of::<INPUT>() as i32) };
        }
    }
}

// run loop sources have nothing to do here: hooks and timers run in our message loop
extern "sysv64" fn rl_current() -> Id {
    send0(host_class("NSRunLoop"), sel!("currentRunLoop"))
}
extern "sysv64" fn rl_nothing(_a: usize, _b: usize, _c: usize) {}
extern "sysv64" fn rl_source(_a: usize, _port: Id, _order: i64) -> Id {
    create_instance(host_class("CFRunLoopSource"), 0)
}
extern "sysv64" fn ax_trusted(_o: usize) -> u8 {
    1
}
extern "sysv64" fn no_windows(_opts: u32, _id: u32) -> Id {
    foundation::new_array(&[])
}

// ---------------------------------------------------------------- CVDisplayLink

struct Link {
    call: usize,
    user: usize,
    run: Arc<AtomicBool>,
}
extern "sysv64" fn dl_create(out: *mut Id) -> i32 {
    let o = create_instance(host_class("CVDisplayLink"), 0);
    set_any(o, Link { call: 0, user: 0, run: Arc::new(AtomicBool::new(false)) });
    store(out, o);
    0
}
extern "sysv64" fn dl_create_for(_d: u32, out: *mut Id) -> i32 {
    dl_create(out)
}
extern "sysv64" fn dl_callback(o: Id, call: usize, user: usize) -> i32 {
    any(o, |l: &mut Link| {
        l.call = call;
        l.user = user;
    });
    0
}
extern "sysv64" fn dl_running(o: Id) -> u8 {
    any(o, |l: &mut Link| l.run.load(Ordering::SeqCst)).unwrap_or(false) as u8
}
extern "sysv64" fn dl_stop(o: Id) -> i32 {
    any(o, |l: &mut Link| l.run.store(false, Ordering::SeqCst));
    0
}
extern "sysv64" fn dl_start(o: Id) -> i32 {
    let Some((call, user)) = any(o, |l: &mut Link| (!l.run.load(Ordering::SeqCst)).then_some((l.call, l.user))).flatten() else { return -6672 };
    if call == 0 {
        return -6671;
    }
    // a fresh flag per start: an old thread that is about to end stays stopped
    let run = Arc::new(AtomicBool::new(true));
    any(o, |l: &mut Link| l.run = run.clone());
    let arg = Box::into_raw(Box::new((retain(o), call, user, run))) as usize;
    shims::darwin::spawn(crate::macrt::arm::sig::note(file!(), stringify!(dl_thread), dl_thread as *const () as usize), arg);
    0
}
extern "sysv64" fn dl_thread(arg: usize) -> usize {
    // SAFETY: box made by `dl_start` for this thread.
    let (o, call, user, run) = *unsafe { Box::from_raw(arg as *mut (Id, usize, usize, Arc<AtomicBool>)) };
    // SAFETY: CVDisplayLinkOutputCallback of the guest.
    let f: extern "sysv64" fn(Id, *const u64, *const u64, u64, *mut u64, usize) -> i32 = unsafe { std::mem::transmute(call) };
    let step = std::time::Duration::from_micros(16_667);
    let mut next = std::time::Instant::now() + step;
    while run.load(Ordering::SeqCst) {
        std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
        next = (next + step).max(std::time::Instant::now());
        if !run.load(Ordering::SeqCst) {
            break;
        }
        // CVTimeStamp: host time in the third word
        let mut ts = [0u64; 10];
        ts[2] = shims::misc::s_mach_absolute_time();
        let mut flags = 0u64;
        let token = pool_push();
        f(o, ts.as_ptr(), ts.as_ptr(), 0, &mut flags, user);
        pool_pop(token);
    }
    release(o);
    0
}

// ---------------------------------------------------------------- login items (Windows "Run" entry)

static TEST_LOGIN: AtomicBool = AtomicBool::new(false);
fn login(on: bool) {
    TEST_LOGIN.store(on, Ordering::SeqCst);
    more::sm_login_item(str_ar(""), on as u64);
}
fn is_login() -> bool {
    if test_mode() { TEST_LOGIN.load(Ordering::SeqCst) } else { more::has_login_item() }
}
extern "sysv64" fn ls_create(_a: usize, _kind: Id, _o: usize) -> Id {
    create_instance(host_class("LSSharedFileList"), 0)
}
extern "sysv64" fn ls_snapshot(_l: Id, seed: *mut u32) -> Id {
    store(seed, 1);
    let i = ar(create_instance(host_class("LSSharedFileListItem"), 0));
    foundation::new_array(if is_login() { std::slice::from_ref(&i) } else { &[] })
}
extern "sysv64" fn ls_url(_i: Id, _f: u32, _e: usize) -> Id {
    retain(send0(send0(host_class("NSBundle"), sel!("mainBundle")), sel!("bundleURL")))
}
extern "sysv64" fn ls_insert(_l: Id, _after: Id, _name: Id, _icon: Id, _url: Id) -> Id {
    login(true);
    create_instance(host_class("LSSharedFileListItem"), 0)
}
extern "sysv64" fn ls_remove(_l: Id, _i: Id) -> i32 {
    login(false);
    0
}

// ---------------------------------------------------------------- open and save panels

#[derive(Default, Clone)]
struct Panel {
    dirs: bool,
    files: bool,
    multi: bool,
    types: Vec<String>,
    name: String,
    title: String,
    start: String,
    picked: Vec<std::path::PathBuf>,
}
fn panel<R: Default>(o: Id, f: impl FnOnce(&mut Panel) -> R) -> R {
    if any(o, |_: &mut Panel| ()).is_none() {
        set_any(o, Panel { files: true, ..Default::default() });
    }
    any(o, f).unwrap_or_default()
}
extern "sysv64" fn pa_new(c: usize, _s: Sel) -> Id {
    ar(create_instance(c, 0))
}
extern "sysv64" fn pa_run(o: Id, _s: Sel) -> i64 {
    let p = panel(o, |p| p.clone());
    if test_mode() {
        out_line("[dialog] Dateiauswahl");
        // tests name the file the dialog would have returned
        let pick = std::env::var("MACHDOCK_TEST_PICK").unwrap_or_default();
        let ok = !pick.is_empty();
        panel(o, |p| p.picked = if ok { vec![pick.into()] } else { Vec::new() });
        return ok as i64;
    }
    let mut d = rfd::FileDialog::new();
    if !p.title.is_empty() {
        d = d.set_title(&p.title);
    }
    if !p.start.is_empty() {
        d = d.set_directory(&p.start);
    }
    if !p.types.is_empty() {
        d = d.add_filter("Dateien", &p.types);
    }
    let save = !is_kind(o, "NSOpenPanel");
    let got: Vec<std::path::PathBuf> = match (save, p.files, p.multi) {
        (true, ..) => d.set_file_name(&p.name).save_file().into_iter().collect(),
        (_, false, false) => d.pick_folder().into_iter().collect(),
        (_, false, true) => d.pick_folders().unwrap_or_default(),
        (_, true, false) => d.pick_file().into_iter().collect(),
        (_, true, true) => d.pick_files().unwrap_or_default(),
    };
    let ok = !got.is_empty();
    panel(o, |p| p.picked = got);
    ok as i64
}
extern "sysv64" fn pa_sheet(o: Id, s: Sel, _w: Id, b: usize) {
    block1(b, pa_run(o, s) as usize)
}
extern "sysv64" fn pa_begin(o: Id, s: Sel, b: usize) {
    block1(b, pa_run(o, s) as usize)
}
extern "sysv64" fn pa_urls(o: Id, _s: Sel) -> Id {
    let v: Vec<Id> = panel(o, |p| p.picked.clone())
        .iter()
        .map(|p| send1(host_class("NSURL"), sel!("fileURLWithPath:"), str_ar(&p.to_string_lossy().replace('\\', "/"))))
        .collect();
    ar(foundation::new_array(&v))
}
extern "sysv64" fn pa_url(o: Id, s: Sel) -> Id {
    foundation::array_items(pa_urls(o, s)).first().copied().unwrap_or(0)
}
extern "sysv64" fn pa_set_dirs(o: Id, _s: Sel, b: u64) {
    panel(o, |p| p.dirs = on(b))
}
extern "sysv64" fn pa_set_files(o: Id, _s: Sel, b: u64) {
    panel(o, |p| p.files = on(b))
}
extern "sysv64" fn pa_set_multi(o: Id, _s: Sel, b: u64) {
    panel(o, |p| p.multi = on(b))
}
extern "sysv64" fn pa_set_types(o: Id, _s: Sel, v: Id) {
    let v: Vec<String> = foundation::array_items(v).into_iter().map(nsstr).filter(|t| !t.contains('.')).collect();
    panel(o, |p| p.types = v)
}
extern "sysv64" fn pa_set_name(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    panel(o, |p| p.name = t)
}
extern "sysv64" fn pa_set_title(o: Id, _s: Sel, t: Id) {
    let t = nsstr(t);
    panel(o, |p| p.title = t)
}
extern "sysv64" fn pa_set_start(o: Id, _s: Sel, u: Id) {
    let t = found2::to_win(&nsstr(send0(u, sel!("path")))).to_string_lossy().into_owned();
    panel(o, |p| p.start = t)
}

// ---------------------------------------------------------------- small things

extern "sysv64" fn media_time() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    1000.0 + START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}
extern "sysv64" fn ev_dx(o: Id, _s: Sel) -> f64 {
    event(o).delta.0
}
extern "sysv64" fn ev_dy(o: Id, _s: Sel) -> f64 {
    event(o).delta.1
}
extern "sysv64" fn ev_cg(o: Id, _s: Sel) -> Id {
    let e = event(o);
    ar(new_cge(CgEvent { kind: e.kind as u32, flags: e.mods, ..wheel_event(e.delta.1 / 10.0, e.delta.0 / 10.0, false) }))
}
extern "sysv64" fn ev_from_cg(_c: usize, _s: Sel, c: Id) -> Id {
    let (kind, flags, dy, dx) = cge(c, |e| (e.kind, e.flags, e.val.get(&96).copied().unwrap_or(0.0), e.val.get(&97).copied().unwrap_or(0.0)));
    let o = create_instance(host_class("NSEvent"), 0);
    rt(|r| r.payload.insert(o, Payload::Event(EventData { kind: kind as u64, mods: flags, delta: (dx, dy), ..Default::default() })));
    ar(o)
}
extern "sysv64" fn ev_mouse(_c: usize, _s: Sel) -> Point {
    let (_, hh, _) = win::screen_rects();
    let p = cursor();
    Point { x: p.x, y: hh - p.y }
}
extern "sysv64" fn fo_bounds(o: Id, _s: Sel) -> Rect {
    let z = font_spec(o).size;
    Rect { x: 0.0, y: -z * 0.25, w: z * 1.3, h: z * 1.25 }
}
extern "sysv64" fn co_same(_c: usize, _s: Sel, c: Id) -> Id {
    c
}
extern "sysv64" fn co_hsba(o: Id, _s: Sel, hp: *mut f64, sp: *mut f64, bp: *mut f64, ap: *mut f64) {
    let [r, g, b, a] = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let hue = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    store(hp, hue);
    store(sp, if max == 0.0 { 0.0 } else { d / max });
    store(bp, max);
    store(ap, a);
}
extern "sysv64" fn co_rgba(o: Id, _s: Sel, rp: *mut f64, gp: *mut f64, bp: *mut f64, ap: *mut f64) {
    let c = color_of(o).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    for (p, v) in [rp, gp, bp, ap].into_iter().zip(c) {
        store(p, v);
    }
}
extern "sysv64" fn mn_popup_at(o: Id, _s: Sel, _item: Id, _at: Point, v: Id) -> i8 {
    more::popup(o, v);
    1
}
extern "sysv64" fn v_display_rect(o: Id, _s: Sel, _r: Rect) {
    invalidate(o)
}
extern "sysv64" fn nib_with_data(o: Id, _s: Sel, d: Id, _b: Id) -> Id {
    set_any(o, found2::data_bytes(d));
    o
}
extern "sysv64" fn main_perform(o: Id, _s: Sel, a: Sel, arg: Id, wait: u64) {
    if crate::macrt::rt::is_main_thread() && on(wait) {
        send1(o, a, arg);
        return;
    }
    retain(o);
    retain(arg);
    extern "sysv64" fn go(p: usize) {
        // SAFETY: box made below for exactly one call.
        let (o, a, arg) = *unsafe { Box::from_raw(p as *mut (Id, Sel, Id)) };
        send1(o, a, arg);
        release(arg);
        release(o);
    }
    dispatch::main_async(crate::macrt::arm::sig::note(file!(), stringify!(go), go as *const () as usize), Box::into_raw(Box::new((o, a, arg))) as usize);
}
// images
extern "sysv64" fn im_lock(o: Id, _s: Sel) {
    let z = more::image_size(o);
    quartz::focus(o, z);
}
extern "sysv64" fn im_unlock(o: Id, _s: Sel) {
    if let Some(b) = quartz::unfocus(o) {
        more::image_add(o, b);
    }
}
extern "sysv64" fn im_cg(o: Id, _s: Sel, _r: usize, _c: Id, _hints: Id) -> Id {
    more::image_rep(o).map_or(0, |b| ar(quartz::new_image(b)))
}
extern "sysv64" fn im_init_cg(o: Id, _s: Sel, c: Id, z: Size) -> Id {
    if let Some(mut b) = quartz::image_bitmap(c) {
        if z.w > 0.0 {
            b.scale = b.w as f64 / z.w;
        }
        more::image_add(o, b);
    }
    o
}
extern "sysv64" fn im_png(o: Id, _s: Sel) -> Id {
    more::image_rep(o).map_or(0, |b| png_data(&b))
}
extern "sysv64" fn br_png(o: Id, _s: Sel, _type: u64, _props: Id) -> Id {
    quartz::image_bitmap(o).map_or(0, |b| png_data(&b))
}
fn png_data(b: &crate::macrt::objc::car::Bitmap) -> Id {
    let mut px = b.bgra.clone();
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        let u = |v: u8| if a == 0 { 0 } else { (v as u32 * 255 / a).min(255) as u8 };
        *p = [u(p[2]), u(p[1]), u(p[0]), p[3]];
    }
    let mut out = std::io::Cursor::new(Vec::new());
    let ok = image::write_buffer_with_format(&mut out, &px, b.w as u32, b.h as u32, image::ExtendedColorType::Rgba8, image::ImageFormat::Png);
    if ok.is_err() { 0 } else { ar(found2::new_data(host_class("NSData"), out.into_inner())) }
}
extern "sysv64" fn br_focused(o: Id, _s: Sel, _r: Rect) -> Id {
    match quartz::snapshot() {
        Some(b) => {
            set_any(o, b);
            o
        }
        None => 0,
    }
}
extern "sysv64" fn br_cg(o: Id, _s: Sel, c: Id) -> Id {
    if let Some(b) = quartz::image_bitmap(c) {
        set_any(o, b);
    }
    o
}
extern "sysv64" fn br_data(o: Id, _s: Sel, d: Id) -> Id {
    match crate::macrt::objc::car::from_file_bytes(&found2::data_bytes(d), 1.0) {
        Some(b) => {
            set_any(o, b);
            o
        }
        None => 0,
    }
}
extern "sysv64" fn br_w(o: Id, _s: Sel) -> i64 {
    quartz::image_bitmap(o).map_or(0, |b| b.w as i64)
}
extern "sysv64" fn br_h(o: Id, _s: Sel) -> i64 {
    quartz::image_bitmap(o).map_or(0, |b| b.h as i64)
}
/// A clear colour is the usual way to get rid of the white background.
extern "sysv64" fn tf_set_bg(o: Id, _s: Sel, c: Id) {
    let c = color_of(c);
    vwrite(o, |d| {
        d.clear_bg = c.is_some_and(|c| c[3] < 0.02);
        if d.kind == Kind::TextField && !d.editable {
            d.fill = c.filter(|c| c[3] >= 0.02);
        }
    });
    more::repaint(o);
}
extern "sysv64" fn c_attr_nothing(_o: Id, _s: Sel, _t: Id) {}

pub fn function_symbol(name: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match name { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => None }
        };
    }
    t! {
        "CATransform3DMakeRotation" => t3_rotation, "NSAccessibilityFrameInView" => ax_frame,
        "CGEventCreate" => ce_create, "CGEventCreateCopy" => ce_copy, "CGEventCreateScrollWheelEvent" | "CGEventCreateScrollWheelEvent2" => ce_wheel2,
        "CGEventGetIntegerValueField" => ce_int, "CGEventSetIntegerValueField" => ce_set_int, "CGEventGetDoubleValueField" => ce_f64,
        "CGEventSetDoubleValueField" => ce_set_f64, "CGEventGetFlags" => ce_flags, "CGEventSetFlags" => ce_set_flags, "CGEventGetType" => ce_type,
        "CGEventGetLocation" | "CGEventGetUnflippedLocation" => ce_loc, "CGEventPost" => ce_post, "CGEventTapPostEvent" => ce_post_tap,
        "CGEventTapCreate" => tap_create, "CGEventTapEnable" => tap_enable, "CGEventTapIsEnabled" => tap_enabled, "CFMachPortInvalidate" => tap_invalidate,
        "CFMachPortCreateRunLoopSource" => rl_source, "CFRunLoopGetCurrent" | "CFRunLoopGetMain" => rl_current,
        "CFRunLoopAddSource" | "CFRunLoopRemoveSource" | "CFRunLoopSourceInvalidate" | "CFRunLoopWakeUp" => rl_nothing,
        "AXIsProcessTrusted" | "AXIsProcessTrustedWithOptions" => ax_trusted, "CGWindowListCopyWindowInfo" => no_windows,
        "CVDisplayLinkCreateWithActiveCGDisplays" => dl_create, "CVDisplayLinkCreateWithCGDisplay" => dl_create_for,
        "CVDisplayLinkSetOutputCallback" => dl_callback, "CVDisplayLinkStart" => dl_start, "CVDisplayLinkStop" => dl_stop,
        "CVDisplayLinkIsRunning" => dl_running, "CVDisplayLinkRelease" => o_release, "CVDisplayLinkRetain" => o_retain,
        "LSSharedFileListCreate" => ls_create, "LSSharedFileListCopySnapshot" => ls_snapshot, "LSSharedFileListItemCopyResolvedURL" => ls_url,
        "LSSharedFileListInsertItemURL" => ls_insert, "LSSharedFileListItemRemove" => ls_remove, "CACurrentMediaTime" => media_time,
    }
}

pub fn reset() {
    POPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    super::super::kvo::reset();
    TAPS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    HOLD.store(0, Ordering::SeqCst);
    quartz::reset();
}

/// Scripted steps: `slide:n=value`, `step:n[-]`, `row:n`, `tab:n`, `popover`, `wheel:notches`, `drag:x,y,x2,y2`.
pub fn script(cmd: &str, arg: &str) {
    let of = |k: Kind| -> Vec<Id> { all_views().into_iter().map(|e| e.1).filter(|&v| vread(v, |d| d.kind == k && !d.hidden)).collect() };
    match cmd {
        // button by the name of its action, for buttons without a title
        "press" => {
            let (name, n) = arg.split_once('=').unwrap_or((arg, "0"));
            let hit: Vec<Id> = of(Kind::Button).into_iter().filter(|&v| vread(v, |d| d.window) != 0 && sel_name(vread(v, |d| d.action)) == name).collect();
            match hit.get(n.parse::<usize>().unwrap_or(0)) {
                Some(&v) => click_control(v, true),
                None => out_line(&format!("[press] kein Knopf mit {name}")),
            }
        }
        "slide" => {
            let (n, x) = arg.split_once('=').unwrap_or(("0", arg));
            if let Some(&v) = of(Kind::Slider).get(n.parse::<usize>().unwrap_or(0)) {
                let (num, f) = vread(v, |d| (d.num, d.frame));
                let x: f64 = x.parse().unwrap_or(0.0);
                mouse(v, 0, 8.0 + part([x, num[1], num[2], 0.0]) * (f.w - 16.0), f.h / 2.0);
            }
        }
        "step" => {
            let n: usize = arg.trim_end_matches('-').parse().unwrap_or(0);
            if let Some(&v) = of(Kind::Stepper).get(n) {
                mouse(v, 0, 5.0, if arg.ends_with('-') { vread(v, |d| d.frame.h) - 1.0 } else { 1.0 });
            }
        }
        "row" => {
            if let Some(&v) = of(Kind::Table).first() {
                let r = tv_row_rect(v, 0, arg.parse().unwrap_or(0));
                mouse(v, 0, 10.0, r.y + r.h / 2.0);
            }
        }
        "tab" => {
            let n: i64 = arg.parse().unwrap_or(0);
            let b = all_views().into_iter().map(|e| e.1).find(|&v| vread(v, |d| d.img_pos == 5 && d.tag == n && d.action == sel!("_machdockTabItem:")));
            match b {
                Some(b) => click_control(b, false),
                None => {
                    if let Some(v) = all_views().into_iter().map(|e| e.1).find(|&v| is_kind(v, "NSTabView")) {
                        tb_show(v, n);
                    }
                }
            }
        }
        "wheel" => {
            let n: f64 = arg.parse().unwrap_or(1.0);
            let kept = offer(wheel_event(n, 0.0, false));
            out_line(&format!("[wheel] {}", if kept { "weitergereicht" } else { "übernommen" }));
        }
        "scroll" => {
            if let Some(&v) = of(Kind::Clip).first() {
                scroll_at(v, (0.0, arg.parse().unwrap_or(-1.0)));
            }
        }
        "drag" => {
            let p: Vec<f64> = arg.split(',').filter_map(|x| x.parse().ok()).collect();
            let v = all_views().into_iter().map(|e| e.1).find(|&v| has_gestures(v) && vread(v, |d| d.window) != 0);
            if let (Some(v), &[a, b, c, d]) = (v, p.as_slice()) {
                mouse(v, 0, a, b);
                for i in 1..=5 {
                    let t = i as f64 / 5.0;
                    mouse(v, 1, a + (c - a) * t, b + (d - b) * t);
                }
                mouse(v, 2, c, d);
            }
        }
        _ => {}
    }
}
/// One line for the test output.
pub fn describe_view(v: Id) -> String {
    let (kind, num) = vread(v, |d| (d.kind, d.num));
    match kind {
        Kind::Slider | Kind::Stepper | Kind::Progress => format!("{kind:?} {} ({}…{})", fmt_double(num[0]), fmt_double(num[1]), fmt_double(num[2])).to_lowercase(),
        Kind::Table => format!("table {} Zeilen, gewählt {:?}", table(v, |t| t.rows), table(v, |t| t.sel.clone())),
        Kind::TextView => textview::describe(v),
        Kind::Text => format!("text \"{}\"", tx_get(v).chars().take(60).collect::<String>().replace('\n', " | ")),
        k => format!("{k:?}").to_lowercase(),
    }
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! cls {
        ($name:literal : $sup:literal, class { $($c:literal => $cf:expr),* $(,)? } inst { $($i:literal => $if:expr),* $(,)? }) => {
            more::add(defs, $name, $sup, &[$(($c, crate::macrt::arm::sig::note(file!(), stringify!($cf), $cf as *const () as usize))),*], &[$(($i, crate::macrt::arm::sig::note(file!(), stringify!($if), $if as *const () as usize))),*]);
        };
    }
    // No tagged strings here: Swift then makes an ordinary one.
    cls!("NSObject": "", class { "newTaggedNSStringWithASCIIBytes_:length_:" => none3 } inst {
        
        "willChangeValueForKey:" => nothing,  "observeValueForKeyPath:ofObject:change:context:" => nothing,
        "performSelectorOnMainThread:withObject:waitUntilDone:" => main_perform, "animator" => me,
    });
    cls!("NSResponder": "NSObject", class {} inst {
        "setAccessibilityLabel:" => nothing, "setAccessibilityRole:" => nothing, "setAccessibilityElement:" => nothing, "setAccessibilityHelp:" => nothing,
        "setAccessibilityTitle:" => nothing, "setAccessibilityValue:" => nothing, "setAccessibilityIdentifier:" => nothing, "setAccessibilityChildren:" => nothing,
        "accessibilityChildren" => nil, "accessibilityLabel" => nil, "setNextResponder:" => nothing, "scrollWheel:" => nothing, "magnifyWithEvent:" => nothing,
        "touchesBeganWithEvent:" => nothing, "touchesMovedWithEvent:" => nothing, "touchesEndedWithEvent:" => nothing, "touchesCancelledWithEvent:" => nothing,
        "mouseEntered:" => nothing, "mouseExited:" => nothing, "rightMouseUp:" => nothing, "otherMouseDown:" => nothing,
    });
    cls!("NSAccessibilityElement": "NSObject", class {} inst {
        "setAccessibilityLabel:" => nothing, "setAccessibilityRole:" => nothing, "setAccessibilityParent:" => nothing, "setAccessibilitySelected:" => nothing,
        "setAccessibilityFrame:" => nothing_r, "setAccessibilityFrameInParentSpace:" => nothing_r, "setAccessibilityChildren:" => nothing,
        "accessibilityLabel" => nil, "accessibilityChildren" => nil, "setAccessibilityEnabled:" => nothing,
    });
    cls!("NSView": "NSResponder", class {} inst {
        "addGestureRecognizer:" => v_add_gesture, "removeGestureRecognizer:" => v_remove_gesture, "gestureRecognizers" => v_gestures,
        "setNeedsDisplayInRect:" => v_display_rect, "enclosingScrollView" => sv_enclosing, "scrollRectToVisible:" => v_scroll_visible,
        "leftAnchor" => an_left, "rightAnchor" => an_right, "topAnchor" => an_top, "bottomAnchor" => an_bottom, "leadingAnchor" => an_lead,
        "trailingAnchor" => an_trail, "widthAnchor" => an_w, "heightAnchor" => an_h, "centerXAnchor" => an_cx, "centerYAnchor" => an_cy,
        "removeConstraints:" => nothing, "removeConstraint:" => nothing, "isOpaque" => nil, "setLayer:" => nothing, "setNextKeyView:" => v_set_next_key,
        "nextKeyView" => v_next_key, "setFocusRingType:" => nothing, "isFlipped" => v_is_flipped, "setAppearance:" => nothing, "addTrackingArea:" => nothing,
        "removeTrackingArea:" => nothing, "trackingAreas" => empty_array, "updateTrackingAreas" => nil, "setAcceptsTouchEvents:" => nothing,
        "setAllowedTouchTypes:" => nothing, "setPostsFrameChangedNotifications:" => nothing, "setClipsToBounds:" => nothing, "registerForDraggedTypes:" => nothing,
        "unregisterDraggedTypes" => nil, "setLayerContentsRedrawPolicy:" => nothing,
    });
    cls!("NSControl": "NSView", class {} inst {
        "setAttributedStringValue:" => c_set_rich, "attributedStringValue" => c_rich, "setRefusesFirstResponder:" => nothing, "setFormatter:" => nothing,
        "setContinuous:" => nothing, "setControlSize:" => nothing, "setUsesSingleLineMode:" => nothing, "setLineBreakMode:" => nothing, "setHighlighted:" => nothing,
    });
    cls!("NSButton": "NSControl", class {} inst { "setAttributedTitle:" => c_set_rich, "attributedTitle" => c_rich, "setAllowsMixedState:" => nothing });
    cls!("NSTextField": "NSControl", class {} inst { "setBackgroundColor:" => tf_set_bg, "setMaximumNumberOfLines:" => nothing, "setPlaceholderAttributedString:" => nothing });
    for name in ["NSSlider", "NSStepper", "NSProgressIndicator"] {
        more::add(defs, name, "NSControl", &[], &[
            ("doubleValue", crate::macrt::arm::sig::note(file!(), stringify!(n_f64), n_f64 as *const () as usize)), ("floatValue", crate::macrt::arm::sig::note(file!(), stringify!(n_f32), n_f32 as *const () as usize)), ("integerValue", crate::macrt::arm::sig::note(file!(), stringify!(n_int), n_int as *const () as usize)),
            ("intValue", crate::macrt::arm::sig::note(file!(), stringify!(n_int), n_int as *const () as usize)), ("stringValue", crate::macrt::arm::sig::note(file!(), stringify!(n_str), n_str as *const () as usize)), ("objectValue", crate::macrt::arm::sig::note(file!(), stringify!(n_obj), n_obj as *const () as usize)),
            ("setDoubleValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_f64), n_set_f64 as *const () as usize)), ("setFloatValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_f32), n_set_f32 as *const () as usize)),
            ("setIntegerValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_int), n_set_int as *const () as usize)), ("setIntValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_i32), n_set_i32 as *const () as usize)),
            ("setObjectValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_obj), n_set_obj as *const () as usize)), ("setStringValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_obj), n_set_obj as *const () as usize)),
            ("minValue", crate::macrt::arm::sig::note(file!(), stringify!(n_min), n_min as *const () as usize)), ("setMinValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_min), n_set_min as *const () as usize)),
            ("maxValue", crate::macrt::arm::sig::note(file!(), stringify!(n_max), n_max as *const () as usize)), ("setMaxValue:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_max), n_set_max as *const () as usize)),
            ("increment", crate::macrt::arm::sig::note(file!(), stringify!(n_inc), n_inc as *const () as usize)), ("setIncrement:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_inc), n_set_inc as *const () as usize)),
            ("numberOfTickMarks", crate::macrt::arm::sig::note(file!(), stringify!(n_ticks), n_ticks as *const () as usize)), ("setNumberOfTickMarks:", crate::macrt::arm::sig::note(file!(), stringify!(n_set_ticks), n_set_ticks as *const () as usize)),
            ("setAllowsTickMarkValuesOnly:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("setTickMarkPosition:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
            ("setValueWraps:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("setAutorepeat:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
            ("setSliderType:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("setVertical:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
            ("setIndeterminate:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("setStyle:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
            ("setDisplayedWhenStopped:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("startAnimation:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
            ("stopAnimation:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)), ("incrementBy:", crate::macrt::arm::sig::note(file!(), stringify!(n_by), n_by as *const () as usize)),
            ("setTrackFillColor:", crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize)),
        ]);
    }
    cls!("NSScrollView": "NSView", class {} inst {
        "documentView" => sv_doc, "setDocumentView:" => sv_set_doc, "contentView" => sv_content, "setContentView:" => sv_set_content, "documentVisibleRect" => sv_visible, "hasVerticalScroller" => yes,
        "setHasVerticalScroller:" => nothing, "setHasHorizontalScroller:" => nothing, "setAutohidesScrollers:" => nothing, "setBorderType:" => nothing,
        "setDrawsBackground:" => nothing, "setBackgroundColor:" => nothing, "setScrollerStyle:" => nothing, "reflectScrolledClipView:" => nothing, "tile" => nil,
        "flashScrollers" => nil, "setVerticalScrollElasticity:" => nothing, "setHorizontalScrollElasticity:" => nothing, "setAutomaticallyAdjustsContentInsets:" => nothing,
    });
    cls!("NSClipView": "NSView", class {} inst {
        "documentView" => sv_doc, "setDocumentView:" => sv_set_doc, "scrollToPoint:" => cv_scroll, "documentVisibleRect" => sv_visible, "setDrawsBackground:" => nothing,
        "setBackgroundColor:" => nothing, "bounds" => cv_bounds, "setBoundsOrigin:" => cv_scroll,
    });
    cls!("NSScroller": "NSControl", class {} inst {});
    cls!("NSTableView": "NSControl", class {} inst {
        "reloadData" => tv_reload, "reloadDataForRowIndexes:columnIndexes:" => tv_reload_some, "setDataSource:" => tv_set_source, "dataSource" => tv_source,
        "setDelegate:" => tv_set_delegate, "delegate" => t_delegate, "numberOfRows" => tv_rows, "numberOfColumns" => tv_ncols, "tableColumns" => tv_cols,
        "addTableColumn:" => tv_add_col, "tableColumnWithIdentifier:" => tv_col_with_id, "selectedRow" => tv_selected, "clickedRow" => tv_clicked,
        "numberOfSelectedRows" => tv_nselected, "selectedRowIndexes" => tv_selection, "selectRowIndexes:byExtendingSelection:" => tv_select, "deselectAll:" => tv_deselect,
        "rowHeight" => tv_row_h, "setRowHeight:" => tv_set_row_h, "setIntercellSpacing:" => tv_set_gap, "setAllowsMultipleSelection:" => tv_set_multi,
        "setDoubleAction:" => tv_set_double, "rowForView:" => tv_row_for, "columnForView:" => tv_col_for, "viewAtColumn:row:makeIfNecessary:" => tv_cell,
        "rectOfRow:" => tv_row_rect, "scrollRowToVisible:" => tv_scroll_row, "makeViewWithIdentifier:owner:" => tv_make, "setBackgroundColor:" => tv_set_bg,
        "beginUpdates" => nil, "endUpdates" => tv_reload, "noteNumberOfRowsChanged" => tv_reload, "setHeaderView:" => nothing, "setUsesAlternatingRowBackgroundColors:" => nothing,
        "setGridStyleMask:" => nothing, "setSelectionHighlightStyle:" => nothing, "setAllowsEmptySelection:" => nothing, "setAllowsColumnReordering:" => nothing,
        "setAllowsColumnResizing:" => nothing, "setStyle:" => nothing, "sizeLastColumnToFit" => nil, "setColumnAutoresizingStyle:" => nothing, "setCornerView:" => nothing,
    });
    outline::extend(defs);
    cls!("NSTableHeaderView": "NSView", class {} inst {});
    cls!("NSTableColumn": "NSObject", class {} inst {
        "initWithIdentifier:" => co_init, "identifier" => g_ident, "setIdentifier:" => s_ident, "width" => co_width, "setWidth:" => co_set_width, "title" => co_title,
        "setTitle:" => co_set_title, "setHidden:" => co_set_hidden, "setMinWidth:" => nothing_f, "setMaxWidth:" => nothing_f, "setResizingMask:" => nothing, "setEditable:" => nothing,
    });
    cls!("NSTableCellView": "NSView", class {} inst {
        "textField" => g_text_field, "setTextField:" => s_text_field, "imageView" => g_image_view, "setImageView:" => s_image_view,
        "objectValue" => g_object_value, "setObjectValue:" => s_object_value, "setBackgroundStyle:" => nothing,
    });
    cls!("NSTableRowView": "NSView", class {} inst {});
    cls!("NSNib": "NSObject", class {} inst { "initWithNibData:bundle:" => nib_with_data });
    cls!("NSText": "NSView", class {} inst {
        "string" => tx_string, "setString:" => tx_set_string, "setEditable:" => tx_set_editable, "isEditable" => tx_is_editable, "setSelectable:" => nothing,
        "font" => c_font, "setFont:" => c_set_font, "textColor" => t_text_color, "setTextColor:" => t_set_text_color, "delegate" => t_delegate, "setDelegate:" => t_set_delegate,
        "scrollRangeToVisible:" => tx_to_range, "selectedRange" => tx_selected, "setBackgroundColor:" => nothing, "setDrawsBackground:" => nothing, "setRichText:" => nothing,
        "setAlignment:" => nothing, "setVerticallyResizable:" => nothing, "setHorizontallyResizable:" => nothing, "setMaxSize:" => nothing_f, "setMinSize:" => nothing_f,
    });
    cls!("NSText": "NSView", class {} inst { "insertText:" => tx_insert, "insertText:replacementRange:" => tx_insert_range, "scrollToEndOfDocument:" => tx_to_end });
    cls!("NSAttributedString": "NSObject", class {} inst {
        "init" => as_init, "initWithString:" => as_init_str, "initWithString:attributes:" => as_init_attrs, "initWithAttributedString:" => as_init_copy, "isEqual:" => as_equal, "isEqualToAttributedString:" => as_equal,
        "string" => as_string, "length" => as_len, "copyWithZone:" => as_copy, "mutableCopyWithZone:" => as_mutable, "attributesAtIndex:effectiveRange:" => as_attrs_at,
        "attributesAtIndex:longestEffectiveRange:inRange:" => as_attrs_long, "attribute:atIndex:effectiveRange:" => as_attr_at, "attribute:atIndex:longestEffectiveRange:inRange:" => as_attr_long,
        "attributedSubstringFromRange:" => as_sub, "enumerateAttribute:inRange:options:usingBlock:" => as_enum_attr, "enumerateAttributesInRange:options:usingBlock:" => as_enum_attrs,
        "size" => as_size, "drawAtPoint:" => as_draw_at, "drawInRect:" => as_draw_in, "drawWithRect:options:context:" => as_draw_opts, "drawWithRect:options:" => as_draw_opts,
        "boundingRectWithSize:options:context:" => as_bounds, "boundingRectWithSize:options:" => as_bounds,
    });
    cls!("NSMutableAttributedString": "NSAttributedString", class {} inst {
        "setAttributes:range:" => as_set_attrs, "addAttributes:range:" => as_add_attrs, "addAttribute:value:range:" => as_add_attr, "removeAttribute:range:" => as_remove_attr,
        "appendAttributedString:" => as_append, "insertAttributedString:atIndex:" => as_insert, "deleteCharactersInRange:" => as_delete, "setAttributedString:" => as_set_rich, "replaceCharactersInRange:withString:" => as_replace,
        "replaceCharactersInRange:withAttributedString:" => as_replace_rich, "beginEditing" => nil, "endEditing" => nil, "setString:" => as_set_string, "mutableString" => as_string,
        "fixAttributesInRange:" => nothing,
    });
    textkit::extend(defs);
    textview::extend(defs);
    cls!("NSLocale": "NSObject", class {} inst { "decimalSeparator" => lo_point });
    cls!("NSString": "NSObject", class {} inst {
        "sizeWithAttributes:" => st_size, "drawAtPoint:withAttributes:" => st_draw_at, "drawInRect:withAttributes:" => st_draw_in,
        "boundingRectWithSize:options:attributes:context:" => st_bounds, "boundingRectWithSize:options:attributes:" => st_bounds,
        "drawWithRect:options:attributes:context:" => st_draw_opts, "drawWithRect:options:attributes:" => st_draw_opts,
    });
    cls!("NSParagraphStyle": "NSObject", class { "defaultParagraphStyle" => ps_default } inst {
        "copyWithZone:" => ps_copy, "mutableCopyWithZone:" => ps_copy, "isEqual:" => ps_equal, "alignment" => ps_align, "lineBreakMode" => ps_break, "lineSpacing" => ps_spacing,
        "lineHeightMultiple" => ps_mult, "minimumLineHeight" => ps_min, "maximumLineHeight" => ps_max, "paragraphSpacingBefore" => ps_before, "paragraphSpacing" => ps_after,
        "headIndent" => ps_head, "firstLineHeadIndent" => ps_first, "tailIndent" => ps_tail, "defaultTabInterval" => ps_tab, "tabStops" => ps_tabs,
    });
    cls!("NSMutableParagraphStyle": "NSParagraphStyle", class {} inst {
        "setAlignment:" => ps_set_align, "setLineBreakMode:" => ps_set_break, "setLineSpacing:" => ps_set_spacing, "setLineHeightMultiple:" => ps_set_mult, "setMinimumLineHeight:" => ps_set_min,
        "setMaximumLineHeight:" => ps_set_max, "setParagraphSpacingBefore:" => ps_set_before, "setParagraphSpacing:" => ps_set_after, "setHeadIndent:" => ps_set_head, "setFirstLineHeadIndent:" => ps_set_first,
        "setTailIndent:" => ps_set_tail, "setDefaultTabInterval:" => ps_set_tab, "setTabStops:" => ps_set_tabs, "addTabStop:" => ps_add_tab, "setParagraphStyle:" => ps_assign,
    });
    cls!("NSTabView": "NSView", class {} inst {
        "tabViewItems" => tb_items, "addTabViewItem:" => tb_add, "numberOfTabViewItems" => tb_count, "tabViewItemAtIndex:" => tb_at, "selectedTabViewItem" => tb_selected, "indexOfTabViewItem:" => tb_index,
        "selectTabViewItemAtIndex:" => tb_select_at, "selectTabViewItem:" => tb_select, "selectTabViewItemWithIdentifier:" => tb_select_id, "_machdockTab:" => tb_from_bar,
        "delegate" => t_delegate, "setDelegate:" => t_set_delegate, "setTabViewType:" => nothing, "setDrawsBackground:" => nothing, "setTabPosition:" => nothing,
    });
    cls!("NSToolbar": "NSObject", class {} inst { "insertItemWithItemIdentifier:atIndex:" => nothing });
    cls!("NSTabViewItem": "NSObject", class { "tabViewItemWithViewController:" => ti_with_vc } inst {
        "initWithIdentifier:" => ti_init_id, "identifier" => g_ident, "setIdentifier:" => s_ident, "label" => ti_label, "setLabel:" => ti_set_label, "image" => ti_image,
        "setImage:" => ti_set_image, "viewController" => ti_vc, "setViewController:" => ti_set_vc, "view" => ti_view, "setView:" => ti_set_view, "setToolTip:" => nothing,
    });
    cls!("NSTabViewController": "NSViewController", class {} inst {
        "loadView" => tc_load, "tabView" => tc_tab_view, "setTabView:" => tc_set_tab_view, "tabViewItems" => tc_items, "setTabViewItems:" => tc_set_items, "addTabViewItem:" => tc_add,
        "selectedTabViewItemIndex" => tc_index, "setSelectedTabViewItemIndex:" => tc_select, "setTabStyle:" => tc_set_style, "_machdockTabItem:" => tc_from_bar,
        "transitionFromViewController:toViewController:options:completionHandler:" => tc_transition, "tabView:willSelectTabViewItem:" => nothing,
        "tabView:didSelectTabViewItem:" => nothing, "setTransitionOptions:" => nothing, "setCanPropagateSelectedChildViewControllerTitle:" => nothing,
    });
    cls!("NSPopover": "NSResponder", class {} inst {
        "contentViewController" => po_vc, "setContentViewController:" => po_set_vc, "behavior" => po_behavior, "setBehavior:" => po_set_behavior, "contentSize" => po_size,
        "setContentSize:" => po_set_size, "delegate" => po_delegate, "setDelegate:" => po_set_delegate, "isShown" => po_shown, "showRelativeToRect:ofView:preferredEdge:" => po_show,
        "close" => po_close, "performClose:" => po_perform_close, "setAnimates:" => nothing, "setAppearance:" => nothing,
    });
    cls!("NSBundle": "NSObject", class { "bundleWithPath:" => bu_with_path, "bundleWithURL:" => bu_with_url } inst {
        "initWithPath:" => bu_init_path, "initWithURL:" => bu_init_url, "executableURL" => bu_exec_url,
    });
    cls!("NSFileManager": "NSObject", class {} inst { "displayNameAtPath:" => fm_display });
    cls!("NSWorkspace": "NSObject", class {} inst { "runningApplications" => ws_running, "frontmostApplication" => ws_front, "iconForFile:" => ws_icon });
    cls!("NSRunningApplication": "NSObject", class { "runningApplicationWithProcessIdentifier:" => ra_with_pid } inst {
        "bundleIdentifier" => ra_ident, "localizedName" => ra_name, "processIdentifier" => ra_pid, "bundleURL" => ra_url, "executableURL" => ra_exec,
        "icon" => ra_icon, "activationPolicy" => nil, "isHidden" => nil, "isFinishedLaunching" => yes, "launchDate" => nil,
    });
    cls!("NSStoryboardSegueTemplate": "NSObject", class {} inst {
        "perform:" => sg_perform, "controller" => sg_controller, "setController:" => sg_set_controller, "storyboard" => sg_storyboard, "setStoryboard:" => sg_set_storyboard,
        "anchorView" => sg_anchor, "setAnchorView:" => sg_set_anchor, "containerView" => sg_container, "setContainerView:" => sg_set_container,
    });
    cls!("NSStoryboardSegue": "NSObject", class {} inst { "identifier" => g_ident, "sourceController" => se_source, "destinationController" => se_dest });
    cls!("NSViewController": "NSResponder", class {} inst {
        "performSegueWithIdentifier:sender:" => vc_perform, "dismissController:" => vc_dismiss, "dismissViewController:" => vc_dismiss_other,
        "presentViewControllerAsSheet:" => vc_present, "presentViewControllerAsModalWindow:" => vc_present,
        "presentViewController:asPopoverRelativeToRect:ofView:preferredEdge:behavior:" => vc_present_popover, "insertChildViewController:atIndex:" => vc_insert_child,
        "transitionFromViewController:toViewController:options:completionHandler:" => vc_transition,
        "preferredContentSize" => vc_pref_size, "updateViewConstraints" => nil, "shouldPerformSegueWithIdentifier:sender:" => yes,
    });
    for name in ["NSGestureRecognizer", "NSClickGestureRecognizer", "NSPanGestureRecognizer", "NSMagnificationGestureRecognizer", "NSRotationGestureRecognizer", "NSPressGestureRecognizer"] {
        more::add(defs, name, if name == "NSGestureRecognizer" { "NSObject" } else { "NSGestureRecognizer" }, &[], &[]);
    }
    cls!("NSGestureRecognizer": "NSObject", class {} inst {
        "initWithTarget:action:" => g_init, "state" => g_state, "setState:" => g_set_state, "view" => g_view, "delegate" => g_delegate, "setDelegate:" => g_set_delegate,
        "setTarget:" => g_set_target, "setAction:" => g_set_action, "setEnabled:" => g_set_enabled, "isEnabled" => g_enabled, "locationInView:" => g_location,
        "setNumberOfClicksRequired:" => g_set_clicks, "setNumberOfTouchesRequired:" => nothing, "setButtonMask:" => nothing, "translationInView:" => g_translation,
        "setTranslation:inView:" => g_set_translation, "velocityInView:" => g_velocity, "magnification" => fzero, "setMagnification:" => nothing_f, "rotation" => fzero,
        "setRotation:" => nothing_f, "setDelaysPrimaryMouseButtonEvents:" => nothing,
    });
    cls!("NSVisualEffectView": "NSView", class {} inst { "setMaterial:" => nothing, "setBlendingMode:" => nothing, "setState:" => nothing, "setEmphasized:" => nothing, "setMaskImage:" => nothing });
    cls!("NSLayoutConstraint": "NSObject", class {
        "constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:" => lc_make, "activateConstraints:" => lc_activate, "deactivateConstraints:" => lc_deactivate,
        "constraintsWithVisualFormat:options:metrics:views:" => empty_array,
    } inst {
        "setActive:" => lc_set_active, "isActive" => lc_active, "constant" => lc_const, "setConstant:" => lc_set_const, "priority" => lc_prio, "setPriority:" => lc_set_prio,
        "setIdentifier:" => s_ident, "identifier" => g_ident,
        "firstItem" => lc_first, "secondItem" => lc_second, "firstAttribute" => lc_at_a, "secondAttribute" => lc_at_b, "relation" => lc_rel, "multiplier" => lc_mul,
    });
    cls!("NSLayoutAnchor": "NSObject", class {} inst {
        "constraintEqualToAnchor:" => an_eq, "constraintEqualToAnchor:constant:" => an_eq_c, "constraintEqualToConstant:" => an_eq_const, "constraintEqualToAnchor:multiplier:" => an_eq_mul, "constraintEqualToAnchor:multiplier:constant:" => an_eq_mc,
        "constraintEqualToSystemSpacingAfterAnchor:multiplier:" => an_eq_s, "constraintEqualToSystemSpacingBelowAnchor:multiplier:" => an_eq_s,
        "constraintGreaterThanOrEqualToAnchor:" => an_ge, "constraintGreaterThanOrEqualToAnchor:constant:" => an_ge_c, "constraintGreaterThanOrEqualToConstant:" => an_ge_const, "constraintGreaterThanOrEqualToAnchor:multiplier:" => an_ge_mul, "constraintGreaterThanOrEqualToAnchor:multiplier:constant:" => an_ge_mc,
        "constraintGreaterThanOrEqualToSystemSpacingAfterAnchor:multiplier:" => an_ge_s, "constraintGreaterThanOrEqualToSystemSpacingBelowAnchor:multiplier:" => an_ge_s,
        "constraintLessThanOrEqualToAnchor:" => an_le, "constraintLessThanOrEqualToAnchor:constant:" => an_le_c, "constraintLessThanOrEqualToConstant:" => an_le_const, "constraintLessThanOrEqualToAnchor:multiplier:" => an_le_mul, "constraintLessThanOrEqualToAnchor:multiplier:constant:" => an_le_mc,
        "constraintLessThanOrEqualToSystemSpacingAfterAnchor:multiplier:" => an_le_s, "constraintLessThanOrEqualToSystemSpacingBelowAnchor:multiplier:" => an_le_s,
    });
    cls!("NSLayoutGuide": "NSObject", class {} inst {
        "leftAnchor" => an_left, "rightAnchor" => an_right, "topAnchor" => an_top, "bottomAnchor" => an_bottom, "leadingAnchor" => an_lead, "trailingAnchor" => an_trail,
        "widthAnchor" => an_w, "heightAnchor" => an_h, "centerXAnchor" => an_cx, "centerYAnchor" => an_cy, "setIdentifier:" => s_ident, "identifier" => g_ident,
    });
    cls!("NSView": "NSResponder", class {} inst { "firstBaselineAnchor" => an_first, "lastBaselineAnchor" => an_last });
    cls!("NSAnimationContext": "NSObject", class {
        "currentContext" => ac_current, "runAnimationGroup:completionHandler:" => ac_run, "runAnimationGroup:" => ac_run1, "beginGrouping" => nil, "endGrouping" => nil,
    } inst { "setDuration:" => nothing_f, "setAllowsImplicitAnimation:" => nothing, "setTimingFunction:" => nothing, "setCompletionHandler:" => nothing, "duration" => fzero });
    cls!("NSFormatter": "NSObject", class {} inst {});
    cls!("NSNumberFormatter": "NSFormatter", class {} inst {
        "init" => nf_init, "stringFromNumber:" => nf_string, "numberFromString:" => nf_number, "setMinimumFractionDigits:" => nf_set_min, "setMaximumFractionDigits:" => nf_set_max,
        "setUsesGroupingSeparator:" => nf_set_group, "setNumberStyle:" => nf_set_style, "setPositivePrefix:" => nf_set_prefix, "setPositiveSuffix:" => nf_set_suffix,
        "setDecimalSeparator:" => nf_set_point, "setMinimumIntegerDigits:" => nothing, "setLocale:" => nothing, "setRoundingMode:" => nothing, "setMinimum:" => nothing, "setMaximum:" => nothing,
    });
    cls!("NSScanner": "NSObject", class { "scannerWithString:" => sc_with, "localizedScannerWithString:" => sc_with } inst {
        "initWithString:" => sc_init, "scanInt:" => sc_int, "scanInteger:" => sc_integer, "scanFloat:" => sc_float, "scanDouble:" => sc_double,
        "scanCharactersFromSet:intoString:" => sc_chars, "scanUpToCharactersFromSet:intoString:" => sc_until_chars, "scanString:intoString:" => sc_string, "isAtEnd" => sc_at_end, "scanHexInt:" => sc_hex, "scanHexLongLong:" => sc_hex,
        "scanLocation" => sc_place, "setScanLocation:" => sc_set_place, "string" => sc_text, "scanUpToString:intoString:" => sc_until, "scanLongLong:" => sc_integer,
        "setCharactersToBeSkipped:" => nothing, "setCaseSensitive:" => nothing,
    });
    cls!("NSSavePanel": "NSObject", class { "savePanel" => pa_new } inst {
        "runModal" => pa_run, "beginSheetModalForWindow:completionHandler:" => pa_sheet, "beginWithCompletionHandler:" => pa_begin, "URL" => pa_url,
        "setNameFieldStringValue:" => pa_set_name, "setTitle:" => pa_set_title, "setMessage:" => nothing, "setPrompt:" => nothing, "setAllowedFileTypes:" => pa_set_types,
        "setDirectoryURL:" => pa_set_start, "setCanCreateDirectories:" => nothing, "setShowsHiddenFiles:" => nothing, "setAllowsOtherFileTypes:" => nothing,
        "setTreatsFilePackagesAsDirectories:" => nothing, "setDelegate:" => nothing,
    });
    cls!("NSOpenPanel": "NSSavePanel", class { "openPanel" => pa_new } inst {
        "URLs" => pa_urls, "setCanChooseDirectories:" => pa_set_dirs, "setCanChooseFiles:" => pa_set_files, "setAllowsMultipleSelection:" => pa_set_multi, "setResolvesAliases:" => nothing,
    });
    cls!("NSEvent": "NSObject", class { "eventWithCGEvent:" => ev_from_cg, "mouseLocation" => ev_mouse } inst {
        "scrollingDeltaX" => ev_dx, "scrollingDeltaY" => ev_dy, "deltaX" => ev_dx, "deltaY" => ev_dy, "CGEvent" => ev_cg, "hasPreciseScrollingDeltas" => nil,
        "phase" => nil, "momentumPhase" => nil, "touchesMatchingPhase:inView:" => nil,
    });
    cls!("NSFont": "NSObject", class {} inst { "boundingRectForFont" => fo_bounds });
    cls!("NSColor": "NSObject", class { "colorWithCGColor:" => co_same } inst {
        "CGColor" => me, "getHue:saturation:brightness:alpha:" => co_hsba, "getRed:green:blue:alpha:" => co_rgba, "colorUsingColorSpace:" => col_to_space,
    });
    cls!("NSMenu": "NSObject", class {} inst { "popUpMenuPositioningItem:atLocation:inView:" => mn_popup_at });
    cls!("NSImage": "NSObject", class {} inst {
        "lockFocus" => im_lock, "unlockFocus" => im_unlock, "CGImageForProposedRect:context:hints:" => im_cg, "initWithCGImage:size:" => im_init_cg, "TIFFRepresentation" => im_png,
    });
    cls!("NSBitmapImageRep": "NSObject", class {} inst {
        "initWithFocusedViewRect:" => br_focused, "initWithCGImage:" => br_cg, "initWithData:" => br_data, "representationUsingType:properties:" => br_png,
        "pixelsWide" => br_w, "pixelsHigh" => br_h, "setSize:" => nothing_f,
    });
    for c in ["CGEvent", "CFMachPort", "CFRunLoopSource", "CVDisplayLink", "LSSharedFileList", "LSSharedFileListItem"] {
        more::add(defs, c, "NSObject", &[], &[]);
    }
}
extern "sysv64" fn col_to_space(o: Id, _s: Sel, _c: Id) -> Id {
    o
}
extern "sysv64" fn v_is_flipped(o: Id, _s: Sel) -> i8 {
    vread(o, |d| matches!(d.kind, Kind::Table | Kind::Text | Kind::TextView)) as i8
}
extern "sysv64" fn cv_bounds(o: Id, _s: Sel) -> Rect {
    vread(o, |d| Rect { x: d.scroll.0, y: d.scroll.1, w: d.frame.w, h: d.frame.h })
}
extern "sysv64" fn vc_dismiss_other(_o: Id, s: Sel, vc: Id) {
    vc_dismiss(vc, s, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_like_number_formatter() {
        assert_eq!(format_number(1234.5, 0, 2, true, ","), "1.234,5");
        assert_eq!(format_number(1234.5, 2, 2, true, "."), "1,234.50");
        assert_eq!(format_number(-0.001, 0, 1, false, "."), "0");
        assert_eq!(format_number(-7.0, 0, 0, false, "."), "-7");
    }
}

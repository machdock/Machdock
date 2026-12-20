//! macOS-style window chrome on Windows: no system title bar, large rounded
//! corners, drag area at the top and traffic-light buttons drawn by the app.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, ScreenToClient, SetWindowRgn};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static HWND_VAL: AtomicIsize = AtomicIsize::new(0);
/// A window without drag area and resize edges (the Dock): every point belongs to the app.
pub static PLAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Corner radius in points (macOS windows ~ 16–26 pt depending on version).
pub const RADIUS: f32 = 18.0;
/// Height of the drag area in points.
pub const DRAG_H: f32 = 44.0;
/// Area (from the left edge, in points) kept clickable for the traffic lights.
pub const LIGHTS_W: f32 = 100.0;

pub fn hwnd() -> HWND { HWND_VAL.load(Ordering::Relaxed) as HWND }

fn scale(h: HWND) -> f32 {
    // SAFETY: valid window handle.
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn maximized(h: HWND) -> bool {
    // SAFETY: valid window handle.
    unsafe { IsZoomed(h) != 0 }
}

fn update_region(h: HWND) {
    // SAFETY: valid window handle; the region is owned by the system after SetWindowRgn.
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        if maximized(h) {
            SetWindowRgn(h, std::ptr::null_mut(), 1);
            return;
        }
        let d = (RADIUS * 2.0 * scale(h)).round() as i32;
        let rgn = CreateRoundRectRgn(0, 0, r.right - r.left + 1, r.bottom - r.top + 1, d, d);
        SetWindowRgn(h, rgn, 1);
    }
}

unsafe extern "system" fn subclass(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wp != 0 => {
            if maximized(h) {
                // A maximized window extends past the monitor by the frame size: inset it.
                // SAFETY: for wParam TRUE lParam points to NCCALCSIZE_PARAMS.
                let p = unsafe { &mut *(lp as *mut NCCALCSIZE_PARAMS) };
                let dpi = unsafe { GetDpiForWindow(h) };
                let f = unsafe { GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
                p.rgrc[0].left += f;
                p.rgrc[0].top += f;
                p.rgrc[0].right -= f;
                p.rgrc[0].bottom -= f;
            }
            0
        }
        WM_NCHITTEST if PLAIN.load(Ordering::Relaxed) => HTCLIENT as LRESULT,
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            let mut rc: RECT = unsafe { std::mem::zeroed() };
            // SAFETY: valid handle and out-pointers.
            unsafe {
                ScreenToClient(h, &mut pt);
                GetClientRect(h, &mut rc);
            }
            let s = scale(h);
            let b = (6.0 * s) as i32;
            if !maximized(h) {
                let (l, r, t, bo) = (pt.x < b, pt.x >= rc.right - b, pt.y < b, pt.y >= rc.bottom - b);
                let hit = match (l, r, t, bo) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, ..) => HTLEFT,
                    (_, true, ..) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (.., true) => HTBOTTOM,
                    _ => 0,
                };
                if hit != 0 { return hit as LRESULT; }
            }
            if pt.y < (DRAG_H * s) as i32 && pt.x > (LIGHTS_W * s) as i32 {
                return HTCAPTION as LRESULT;
            }
            HTCLIENT as LRESULT
        }
        WM_SIZE | WM_DPICHANGED => {
            // SAFETY: forwarding to the next window procedure.
            let r = unsafe { DefSubclassProc(h, msg, wp, lp) };
            update_region(h);
            r
        }
        // SAFETY: forwarding to the next window procedure.
        _ => unsafe { DefSubclassProc(h, msg, wp, lp) },
    }
}

/// Installs the custom chrome on the app window.
pub fn install(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(w) = handle.as_raw() else { return };
    let h = w.hwnd.get() as HWND;
    HWND_VAL.store(h as isize, Ordering::Relaxed);
    // SAFETY: the window belongs to this thread; the subclass lives as long as the window.
    unsafe {
        SetWindowSubclass(h, Some(subclass), 0x57494E4D, 0);
        SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    update_region(h);
}

pub fn close() {
    // SAFETY: posting to our own window.
    unsafe { PostMessageW(hwnd(), WM_CLOSE, 0, 0); }
}
pub fn minimize() {
    // SAFETY: valid handle (or null, which is ignored).
    unsafe { ShowWindow(hwnd(), SW_MINIMIZE); }
}
pub fn toggle_maximize() {
    let h = hwnd();
    // SAFETY: valid handle (or null, which is ignored).
    unsafe { ShowWindow(h, if maximized(h) { SW_RESTORE } else { SW_MAXIMIZE }); }
}

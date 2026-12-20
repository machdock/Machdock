//! The menu-bar status item as a Windows tray icon: the Drop outline (white or
//! black like a template image, with an orange dot while running), left click
//! toggles the popover, right click shows the original's menu.

use super::gfx::{self, Canvas, Rgba};
use super::win::{self, WM_TRAY};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, GetDC, HGDIOBJ, ReleaseDC};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

pub struct Tray {
    icon: HICON,
    added: bool,
    running: bool,
}

fn light_taskbar() -> bool {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    key.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .map(|v| v == 1)
        .unwrap_or(false)
}

/// An HICON from a canvas (premultiplied RGBA).
pub fn icon_from_canvas(c: &Canvas) -> HICON {
    let (w, h) = (c.pm.width() as i32, c.pm.height() as i32);
    // SAFETY: a DIB section filled here; the icon copies the bitmaps, which are then deleted.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), dc);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (d, s) in dst.chunks_exact_mut(4).zip(c.pm.data().chunks_exact(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        let mask = CreateBitmap(w, h, 1, 1, std::ptr::null());
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color as HGDIOBJ);
        DeleteObject(mask as HGDIOBJ);
        icon
    }
}

fn render_icon(running: bool) -> HICON {
    let s = win::scale_at(0, 0);
    let mut c = Canvas::new(16.0, 16.0, s);
    let ink = if light_taskbar() { Rgba::hex(0x1A1A1A) } else { Rgba::WHITE };
    if let Some(p) = gfx::drop_path(0.2, 0.2, 16.0) {
        c.stroke_path(&p, ink, 1.3);
    }
    if running {
        c.circle(12.6, 12.6, 3.1, Rgba::hex(0xFF6233));
    }
    icon_from_canvas(&c)
}

fn wide_into(dst: &mut [u16], s: &str) {
    for (i, u) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = u;
        dst[i + 1] = 0;
    }
}

impl Tray {
    pub fn new() -> Tray {
        Tray { icon: std::ptr::null_mut(), added: false, running: false }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: a zeroed plain-data struct.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = win::owner().h();
        d.uID = 1;
        d
    }

    /// Adds or updates the icon and its tooltip.
    pub fn update(&mut self, running: bool, tip: &str) {
        if self.icon.is_null() || running != self.running {
            let old = self.icon;
            self.icon = render_icon(running);
            self.running = running;
            if !old.is_null() {
                // SAFETY: our own icon, replaced below.
                unsafe { DestroyIcon(old) };
            }
        }
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        wide_into(&mut d.szTip, tip);
        // SAFETY: valid struct for the shell.
        unsafe {
            if !self.added {
                if Shell_NotifyIconW(NIM_ADD, &d) != 0 {
                    self.added = true;
                    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &d);
                }
            } else {
                Shell_NotifyIconW(NIM_MODIFY, &d);
            }
        }
    }

    /// The icon's rect on screen (physical pixels), if the shell knows it.
    pub fn rect(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: win::owner().h(), uID: 1, guidItem: unsafe { std::mem::zeroed() } };
        let mut r: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: valid identifier and out-pointer.
        let hr = unsafe { Shell_NotifyIconGetRect(&id, &mut r) };
        if hr == 0 && r.right > r.left { Some(r) } else { None }
    }

    pub fn remove(&mut self) {
        if self.added {
            let d = self.data();
            // SAFETY: removing our own icon.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
            self.added = false;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        if !self.icon.is_null() {
            // SAFETY: our own icon.
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

/// Tray callback codes (NOTIFYICON_VERSION_4: the event is in LOWORD(lParam)).
pub const CLICK: u32 = NIN_SELECT;
pub const KEYSELECT: u32 = NIN_SELECT + 1;
pub const CONTEXT: u32 = 0x007B; // WM_CONTEXTMENU
pub const RBUTTONUP: u32 = 0x0205;

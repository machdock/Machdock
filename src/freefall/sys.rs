//! Small Windows helpers: clipboard (text and pictures), key state, icons.

use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;

fn put(format: u32, bytes: &[u8]) -> bool {
    // SAFETY: the global block is filled and handed to the clipboard, which owns it then.
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        if g.is_null() {
            return false;
        }
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            GlobalFree(g);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(g);
        if SetClipboardData(format, g as HANDLE).is_null() {
            GlobalFree(g);
            return false;
        }
        true
    }
}

/// Puts text on the clipboard.
pub fn set_text(text: &str) -> bool {
    let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: clipboard open/close pair on this thread.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let ok = put(CF_UNICODETEXT, &bytes);
        CloseClipboard();
        ok
    }
}

/// Text on the clipboard, if any.
pub fn get_text() -> Option<String> {
    // SAFETY: clipboard open/close pair; the handle is only read while locked.
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        out
    }
}

/// Puts a PNG picture on the clipboard (as PNG and as a DIB for older apps).
pub fn set_png(png: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else { return false };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    // BITMAPINFOHEADER + bottom-up BGRA rows.
    let mut dib = Vec::with_capacity(40 + (w * h * 4) as usize);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(w as i32).to_le_bytes());
    dib.extend_from_slice(&(h as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&(w * h * 4).to_le_bytes());
    dib.extend_from_slice(&2835i32.to_le_bytes());
    dib.extend_from_slice(&2835i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..h).rev() {
        for x in 0..w {
            let p = rgba.get_pixel(x, y).0;
            dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    let name: Vec<u16> = "PNG".encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: clipboard open/close pair on this thread.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let png_fmt = RegisterClipboardFormatW(name.as_ptr());
        let a = put(png_fmt, png);
        let b = put(CF_DIB, &dib);
        CloseClipboard();
        a || b
    }
}

pub fn key_down(vk: u16) -> bool {
    // SAFETY: plain key state query.
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

pub fn ctrl() -> bool {
    key_down(0x11)
}

pub fn shift() -> bool {
    key_down(0x10)
}

/// Decodes base64 (standard alphabet, padding optional).
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_roundtrip_known() {
        assert_eq!(super::base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(super::base64_decode("aGk").unwrap(), b"hi");
        assert!(super::base64_decode("**").is_none());
    }
}

/// The program name (file stem) of the process that owns a window.
pub fn window_process_name(w: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    // SAFETY: plain Win32 queries with valid out-pointers; the process handle is closed.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == std::process::id() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        if !ok {
            return None;
        }
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        path.file_stem().map(|s| s.to_string_lossy().to_string())
    }
}

/// Apps with a visible, titled top-level window (Private mode's app list).
pub fn window_apps() -> Vec<String> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowTextLengthW, IsWindowVisible, WS_EX_TOOLWINDOW};
    unsafe extern "system" fn each(w: HWND, lp: LPARAM) -> i32 {
        // SAFETY: lp is the Vec passed below; window queries are plain reads.
        unsafe {
            let out = &mut *(lp as *mut Vec<String>);
            if IsWindowVisible(w) == 0 || GetWindowTextLengthW(w) == 0 {
                return 1;
            }
            if GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
                return 1;
            }
            if let Some(n) = window_process_name(w)
                && !out.contains(&n)
                && !n.eq_ignore_ascii_case("explorer")
                && !n.eq_ignore_ascii_case("TextInputHost")
                && !n.eq_ignore_ascii_case("ApplicationFrameHost")
            {
                out.push(n);
            }
            1
        }
    }
    let mut v: Vec<String> = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(each), &mut v as *mut Vec<String> as LPARAM) };
    v.sort_by_key(|a| a.to_lowercase());
    v
}

/// "Open Freefall at login": a Run entry for this install (HKCU, this user only).
pub fn set_run_at_login(on: bool, install_dir: &std::path::Path) {
    let Ok((key, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run") else { return };
    let name = "Machdock Freefall";
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value(name, &format!("\"{}\" --brain-app \"{}\"", exe.display(), install_dir.display()));
        }
    } else {
        let _ = key.delete_value(name);
    }
}

/// Opens a URI or file with its default handler (ms-settings: pages, folders).
pub fn open_uri(uri: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let w: Vec<u16> = uri.encode_utf16().chain(Some(0)).collect();
    let op: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    // SAFETY: valid strings for the call.
    unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), w.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
}

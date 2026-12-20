//! Background mode on Windows: acts inside the target app with posted window
//! messages, so the user's pointer and keyboard focus stay where they are
//! (the role of the Swift app's background backend and of the official
//! Windows client's `background.rs`). Window messages cannot hold modifier
//! keys for apps that read the real keyboard state, so chords are best effort.

use crate::brainclient::Geom;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The window the last background click went to: typing follows it.
static LAST: AtomicIsize = AtomicIsize::new(0);

fn lparam_xy(x: i32, y: i32) -> LPARAM {
    ((y as u16 as u32) << 16 | (x as u16 as u32)) as LPARAM
}

fn post(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    // SAFETY: posting a message to another window; no pointers are passed.
    unsafe { PostMessageW(h, msg, wp, lp) != 0 }
}

/// The deepest child window at a screen point, and the point in its client coordinates.
fn window_at(x: i32, y: i32) -> Option<(HWND, i32, i32)> {
    // SAFETY: window queries with plain values.
    unsafe {
        let mut h = WindowFromPoint(POINT { x, y });
        if h.is_null() {
            return None;
        }
        loop {
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            let c = ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
            if c.is_null() || c == h {
                break;
            }
            h = c;
        }
        let mut p = POINT { x, y };
        ScreenToClient(h, &mut p);
        Some((h, p.x, p.y))
    }
}

fn focus_window() -> HWND {
    let last = LAST.load(Ordering::Relaxed) as HWND;
    // SAFETY: window queries.
    unsafe {
        if !last.is_null() && IsWindow(last) != 0 {
            // The focused control in the clicked window's thread.
            let tid = GetWindowThreadProcessId(last, std::ptr::null_mut());
            let mut gi: GUITHREADINFO = std::mem::zeroed();
            gi.cbSize = size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(tid, &mut gi) != 0 && !gi.hwndFocus.is_null() {
                return gi.hwndFocus;
            }
            return last;
        }
        let fg = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
        let mut gi: GUITHREADINFO = std::mem::zeroed();
        gi.cbSize = size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut gi) != 0 && !gi.hwndFocus.is_null() { gi.hwndFocus } else { fg }
    }
}

fn nums(rest: &str) -> Vec<f64> {
    rest.split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

pub fn vk_for(name: &str) -> Option<u16> {
    let n = name.trim().to_ascii_lowercase();
    Some(match n.as_str() {
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "space" => 0x20,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "ctrl" | "control" | "cmd" | "command" => 0x11,
        "alt" | "option" => 0x12,
        "shift" => 0x10,
        "win" | "super" => 0x5B,
        _ => {
            if let Some(f) = n.strip_prefix('f').and_then(|d| d.parse::<u16>().ok())
                && (1..=24).contains(&f)
            {
                return Some(0x70 + f - 1);
            }
            let mut ch = n.chars();
            match (ch.next(), ch.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u16,
                _ => return None,
            }
        }
    })
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix(['"', '“']).unwrap_or(t);
    let t = t.strip_suffix(['"', '”']).unwrap_or(t);
    t.replace("\\n", "\n").replace("\\\"", "\"")
}

/// Runs one command line in Background mode.
pub fn run(line: &str, target: Option<(f64, f64)>, g: &Geom) -> Result<(), String> {
    let l = line.trim();
    let (verb, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
    let verb = verb.to_ascii_lowercase();
    let point = |n: &[f64]| -> Option<(i32, i32)> {
        let (x, y) = match target {
            Some(t) => t,
            None if n.len() >= 2 => (n[0], n[1]),
            None => return None,
        };
        let (sx, sy) = g.to_screen(x, y);
        Some((sx.round() as i32, sy.round() as i32))
    };
    match verb.as_str() {
        "click" | "double" | "doubleclick" | "dblclick" | "rightclick" => {
            let n = nums(rest);
            let (x, y) = point(&n).ok_or("bad_command: click needs X Y")?;
            let (h, cx, cy) = window_at(x, y).ok_or("background: no window there")?;
            LAST.store(h as isize, Ordering::Relaxed);
            let right = verb == "rightclick" || rest.contains("right");
            let (down, up, mk) = if right { (WM_RBUTTONDOWN, WM_RBUTTONUP, 0x0002) } else { (WM_LBUTTONDOWN, WM_LBUTTONUP, 0x0001) };
            let lp = lparam_xy(cx, cy);
            let times = if verb.starts_with("double") || verb == "dblclick" { 2 } else { 1 };
            post(h, WM_MOUSEMOVE, 0, lp);
            for i in 0..times {
                if i == 1 {
                    post(h, WM_LBUTTONDBLCLK, mk, lp);
                } else {
                    post(h, down, mk, lp);
                }
                post(h, up, 0, lp);
            }
            Ok(())
        }
        "move" | "hover" => {
            let n = nums(rest);
            if let Some((x, y)) = point(&n)
                && let Some((h, cx, cy)) = window_at(x, y)
            {
                post(h, WM_MOUSEMOVE, 0, lparam_xy(cx, cy));
            }
            Ok(())
        }
        "type" | "write" => {
            let text = unquote(rest);
            let h = focus_window();
            if h.is_null() {
                return Err("background: no window to type into".into());
            }
            for u in text.encode_utf16() {
                if u == '\n' as u16 {
                    post(h, WM_KEYDOWN, 0x0D, 1);
                    post(h, WM_CHAR, 0x0D, 1);
                    post(h, WM_KEYUP, 0x0D, 0xC000_0001u32 as LPARAM);
                } else {
                    post(h, WM_CHAR, u as WPARAM, 1);
                }
            }
            Ok(())
        }
        "press" | "key" | "hotkey" | "keypress" => {
            let keys: Vec<u16> = rest.split(['+', ' ']).filter(|k| !k.is_empty()).map(|k| vk_for(k).ok_or(format!("bad_command: unknown key {k}"))).collect::<Result<_, _>>()?;
            if keys.is_empty() {
                return Err("bad_command: press needs a key".into());
            }
            let h = focus_window();
            for k in &keys {
                post(h, WM_KEYDOWN, *k as WPARAM, 1);
            }
            for k in keys.iter().rev() {
                post(h, WM_KEYUP, *k as WPARAM, 0xC000_0001u32 as LPARAM);
            }
            Ok(())
        }
        "scroll" => {
            let n = nums(rest);
            let (x, y) = point(&n).ok_or("bad_command: scroll needs X Y")?;
            let dy = n.get(3).copied().unwrap_or(0.0);
            let dx = n.get(2).copied().unwrap_or(0.0);
            let (h, _, _) = window_at(x, y).ok_or("background: no window there")?;
            let lp = lparam_xy(x, y);
            if dy != 0.0 {
                // Positive dy scrolls down (content moves up): a negative wheel delta.
                let notches = (dy / 100.0).round().clamp(-20.0, 20.0) as i32;
                let delta = -(if notches == 0 { dy.signum() as i32 } else { notches }) * 120;
                post(h, WM_MOUSEWHEEL, ((delta as i16 as u16 as usize) << 16) as WPARAM, lp);
            }
            if dx != 0.0 {
                let notches = (dx / 100.0).round().clamp(-20.0, 20.0) as i32;
                let delta = (if notches == 0 { dx.signum() as i32 } else { notches }) * 120;
                post(h, WM_MOUSEHWHEEL, ((delta as i16 as u16 as usize) << 16) as WPARAM, lp);
            }
            Ok(())
        }
        "wait" | "sleep" => {
            let ms = nums(rest).first().copied().unwrap_or(0.0).clamp(0.0, 10_000.0);
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
            Ok(())
        }
        "release" => Ok(()),
        "drag" | "hold" => Err("background_unsupported: use Drive mode for drags and held keys".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_virtual_keys() {
        assert_eq!(vk_for("Enter"), Some(0x0D));
        assert_eq!(vk_for("a"), Some(b'A' as u16));
        assert_eq!(vk_for("f5"), Some(0x74));
        assert_eq!(vk_for("cmd"), Some(0x11));
        assert_eq!(vk_for("nope"), None);
    }

    #[test]
    fn numbers_parse_loosely() {
        assert_eq!(nums("10, 20 left"), vec![10.0, 20.0]);
        assert_eq!(unquote("\"Jev\""), "Jev");
    }
}

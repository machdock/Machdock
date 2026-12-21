//! Win32 plumbing for the AppKit layer: constants, wide strings, per-thread GUI setup
//! (DPI awareness, visual styles), fonts, text measurement, screen metrics.

use std::collections::HashMap;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static MAIN_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Remembers the calling thread as the one running the message loop.
pub fn set_main_thread() {
    // SAFETY: plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    MAIN_THREAD.store(id, std::sync::atomic::Ordering::SeqCst);
}
/// Wakes the message loop so that it looks at the main dispatch queue.
pub fn wake_main() {
    let id = MAIN_THREAD.load(std::sync::atomic::Ordering::SeqCst);
    if id != 0 {
        // SAFETY: WM_NULL to a thread of this process.
        unsafe { PostThreadMessageW(id, 0, 0, 0) };
    }
}

// Plain numeric constants (well-known Win32 values).
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_CUT: u32 = 0x0300;
pub const WM_COPY: u32 = 0x0301;
pub const WM_PASTE: u32 = 0x0302;
pub const WM_CLEAR: u32 = 0x0303;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_UNDO: u32 = 0x00C7;
pub const EM_SETREADONLY: u32 = 0x00CF;
pub const EM_SETCUEBANNER: u32 = 0x1501;
pub const BM_GETCHECK: u32 = 0x00F0;
pub const BM_SETCHECK: u32 = 0x00F1;
pub const BN_CLICKED: u32 = 0;
pub const EN_CHANGE: u32 = 0x0300;

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x200;
pub const WS_EX_CONTROLPARENT: u32 = 0x10000;
pub const WS_EX_APPWINDOW: u32 = 0x40000;
pub const BS_DEFPUSHBUTTON: u32 = 1;
pub const BS_AUTOCHECKBOX: u32 = 3;
pub const BS_RADIOBUTTON: u32 = 4;
pub const BS_PUSHLIKE: u32 = 0x1000;
pub const SS_CENTER: u32 = 1;
pub const SS_RIGHT: u32 = 2;
pub const SS_LEFTNOWORDWRAP: u32 = 0xC;
pub const SS_NOPREFIX: u32 = 0x80;
pub const ES_CENTER: u32 = 1;
pub const ES_RIGHT: u32 = 2;
pub const ES_AUTOHSCROLL: u32 = 0x80;
pub const ES_READONLY: u32 = 0x800;
pub const ES_PASSWORD: u32 = 0x20;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOW: i32 = 5;
pub const SW_MINIMIZE: i32 = 6;
pub const SW_SHOWNA: i32 = 8;
pub const SWP_NOSIZE: u32 = 1;
pub const SWP_NOMOVE: u32 = 2;
pub const SWP_NOZORDER: u32 = 4;
pub const SWP_NOACTIVATE: u32 = 0x10;
pub const MF_GRAYED: u32 = 1;
pub const MF_CHECKED: u32 = 8;
pub const MF_POPUP: u32 = 0x10;
pub const MF_SEPARATOR: u32 = 0x800;
pub const FVIRTKEY: u8 = 1;
pub const FSHIFT: u8 = 4;
pub const FCONTROL: u8 = 8;
pub const FALT: u8 = 0x10;
pub const COLOR_BTNFACE: i32 = 15;
pub const COLOR_WINDOW: i32 = 5;
pub const VK_RETURN: usize = 0x0D;
pub const IDOK: u16 = 1;
pub const CBS_DROPDOWNLIST: u32 = 3;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const CBN_SELCHANGE: u32 = 1;
pub const CB_ADDSTRING: u32 = 0x0143;
pub const CB_GETCURSEL: u32 = 0x0147;
pub const CB_RESETCONTENT: u32 = 0x014B;
pub const CB_SETCURSEL: u32 = 0x014E;
pub const IDCANCEL: u16 = 2;

pub type Hwnd = usize;

pub fn h(v: usize) -> HWND {
    v as HWND
}

/// UTF-16, NUL-terminated.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn get_text(hwnd: Hwnd) -> String {
    // SAFETY: buffer sized from GetWindowTextLengthW (+1 for NUL).
    unsafe {
        let n = GetWindowTextLengthW(h(hwnd));
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(h(hwnd), buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

pub fn set_text(hwnd: Hwnd, s: &str) {
    let w = wide(&s.replace('\n', "\r\n").replace("\r\r\n", "\r\n"));
    // SAFETY: valid NUL-terminated UTF-16 string.
    unsafe { SetWindowTextW(h(hwnd), w.as_ptr()) };
}

pub fn dpi_of(hwnd: Hwnd) -> u32 {
    // SAFETY: plain query; 0 for invalid handles.
    let d = if hwnd != 0 { unsafe { GetDpiForWindow(h(hwnd)) } } else { 0 };
    if d == 0 { unsafe { GetDpiForSystem() }.max(96) } else { d }
}

pub fn scale_of(hwnd: Hwnd) -> f64 {
    dpi_of(hwnd) as f64 / 96.0
}

/// Primary screen and work area in points (Cocoa coordinates, origin bottom-left).
pub fn screen_rects() -> (f64, f64, [f64; 4]) {
    let s = scale_of(0);
    // SAFETY: plain metric queries; RECT out-parameter.
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN) as f64 / s;
        let hgt = GetSystemMetrics(SM_CYSCREEN) as f64 / s;
        let mut rc: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rc as *mut RECT as *mut _, 0);
        let (l, t, r, b) = (rc.left as f64 / s, rc.top as f64 / s, rc.right as f64 / s, rc.bottom as f64 / s);
        (w, hgt, [l, hgt - b, r - l, b - t])
    }
}

// ---------------------------------------------------------------- per-thread setup

static GUI_THREAD: Mutex<u32> = Mutex::new(0);

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>"#;

/// Prepare the current (guest) thread for windows: per-monitor DPI awareness,
/// Common Controls 6 visual styles, window classes. Idempotent per thread.
pub fn gui_init(wndproc: WNDPROC, viewproc: WNDPROC) {
    // SAFETY: trivial Win32 call.
    let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    {
        let mut g = GUI_THREAD.lock().unwrap_or_else(|e| e.into_inner());
        if *g == tid {
            return;
        }
        *g = tid;
    }
    // SAFETY: Win32 setup calls with valid arguments; failures are tolerated (older
    // systems / already configured process).
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        use windows_sys::Win32::System::ApplicationInstallationAndServicing::{ACTCTXW, ActivateActCtx, CreateActCtxW};
        let path = std::env::temp_dir().join("machdock-commoncontrols6.manifest");
        if std::fs::read_to_string(&path).ok().as_deref() != Some(MANIFEST) {
            let _ = std::fs::write(&path, MANIFEST);
        }
        let wp = wide(&path.to_string_lossy());
        let mut ctx: ACTCTXW = std::mem::zeroed();
        ctx.cbSize = std::mem::size_of::<ACTCTXW>() as u32;
        ctx.lpSource = wp.as_ptr();
        let hctx = CreateActCtxW(&ctx);
        if hctx as isize != -1 {
            let mut cookie = 0usize;
            ActivateActCtx(hctx, &mut cookie);
        }
        use windows_sys::Win32::UI::Controls::{INITCOMMONCONTROLSEX, InitCommonControlsEx};
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: 0x4000 | 0xFF };
        InitCommonControlsEx(&icc);
        let hinst = GetModuleHandleW(std::ptr::null());
        let mut icon = LoadIconW(hinst, 1 as _);
        if icon.is_null() {
            icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        }
        let cls = wide("MachdockNSWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: wndproc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);
        let vcls = wide("MachdockNSView");
        let vc = WNDCLASSEXW {
            lpfnWndProc: viewproc,
            lpszClassName: vcls.as_ptr(),
            hIcon: std::ptr::null_mut(),
            hIconSm: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            style: 0,
            ..wc
        };
        RegisterClassExW(&vc);
    }
}

pub fn hinstance() -> usize {
    // SAFETY: handle of the running executable.
    unsafe { GetModuleHandleW(std::ptr::null()) as usize }
}

// ---------------------------------------------------------------- fonts

static FONTS: Mutex<Option<HashMap<(i32, bool, bool), usize>>> = Mutex::new(None);

/// Cached GDI font: `size` in points (Cocoa), `scale` = DPI/96.
pub fn font(size: f64, bold: bool, mono: bool, scale: f64) -> usize {
    let px = (size * scale).round().max(1.0) as i32;
    let mut g = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(&f) = m.get(&(px, bold, mono)) {
        return f;
    }
    let face = wide(if mono { "Consolas" } else { "Segoe UI" });
    // SAFETY: valid face name; returns null on failure (then the system font is used).
    let f = unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face.as_ptr(),
        )
    } as usize;
    m.insert((px, bold, mono), f);
    f
}

/// Text extent in points for `size`-pt text (measured at 96 DPI).
pub fn measure(text: &str, size: f64, bold: bool, mono: bool) -> (f64, f64) {
    type Known = HashMap<(String, u64, bool, bool), (f64, f64)>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let key = (text.to_string(), size.to_bits(), bold, mono);
    if let Some(k) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key)) {
        return *k;
    }
    let s = measure_new(text, size, bold, mono);
    if text.len() < 200 {
        let mut g = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 20_000 {
            m.clear();
        }
        m.insert(key, s);
    }
    s
}

fn measure_new(text: &str, size: f64, bold: bool, mono: bool) -> (f64, f64) {
    let f = font(size, bold, mono, 1.0);
    let lines: Vec<&str> = if text.is_empty() { vec![""] } else { text.split('\n').collect() };
    let mut w = 0f64;
    let mut hgt = 0f64;
    // SAFETY: screen DC borrowed and released; font selected and restored.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let old = SelectObject(dc, f as HGDIOBJ);
        for l in &lines {
            let wl = wide(if l.is_empty() { " " } else { l });
            let mut sz = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, wl.as_ptr(), (wl.len() - 1) as i32, &mut sz);
            if !l.is_empty() {
                w = w.max(sz.cx as f64);
            }
            hgt += sz.cy as f64;
        }
        SelectObject(dc, old);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    (w.ceil(), hgt.ceil())
}

pub fn rgb(c: [f64; 4]) -> u32 {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    b(c[0]) | (b(c[1]) << 8) | (b(c[2]) << 16)
}

// ---------------------------------------------------------------- task dialog

type TaskDialogIndirectFn = unsafe extern "system" fn(
    *const windows_sys::Win32::UI::Controls::TASKDIALOGCONFIG,
    *mut i32,
    *mut i32,
    *mut windows_sys::core::BOOL,
) -> i32;

/// Show a modal alert. Returns the 0-based index of the pressed button.
pub fn alert(owner: Hwnd, title: &str, message: &str, info: &str, buttons: &[String], critical: bool) -> usize {
    use windows_sys::Win32::UI::Controls::{TASKDIALOG_BUTTON, TASKDIALOGCONFIG};
    let buttons: Vec<String> = if buttons.is_empty() { vec!["OK".into()] } else { buttons.to_vec() };
    // SAFETY: comctl32 v6 is loaded under the activation context; the function pointer
    // matches TaskDialogIndirect; all strings outlive the call.
    unsafe {
        let lib = LoadLibraryW(wide("comctl32.dll").as_ptr());
        let proc_ = if lib.is_null() { None } else { GetProcAddress(lib, c"TaskDialogIndirect".as_ptr() as *const u8) };
        if let Some(p) = proc_ {
            let f: TaskDialogIndirectFn = std::mem::transmute(p);
            let wt = wide(title);
            let wm = wide(message);
            let wi = wide(info);
            let texts: Vec<Vec<u16>> = buttons.iter().map(|b| wide(b)).collect();
            let btns: Vec<TASKDIALOG_BUTTON> = texts
                .iter()
                .enumerate()
                .map(|(i, t)| TASKDIALOG_BUTTON { nButtonID: 1000 + i as i32, pszButtonText: t.as_ptr() })
                .collect();
            let mut cfg: TASKDIALOGCONFIG = std::mem::zeroed();
            cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
            cfg.hwndParent = h(owner);
            cfg.dwFlags = 0x0008 | 0x1000; // TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW
            cfg.pszWindowTitle = wt.as_ptr();
            if critical {
                cfg.Anonymous1.pszMainIcon = (-2isize) as usize as *const u16; // TD_ERROR_ICON
            }
            cfg.pszMainInstruction = wm.as_ptr();
            cfg.pszContent = if info.is_empty() { std::ptr::null() } else { wi.as_ptr() };
            cfg.cButtons = btns.len() as u32;
            cfg.pButtons = btns.as_ptr();
            cfg.nDefaultButton = 1000;
            let mut pressed = 0i32;
            if f(&cfg, &mut pressed, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return if (1000..1000 + btns.len() as i32).contains(&pressed) {
                    (pressed - 1000) as usize
                } else {
                    // closed with Escape / X: Cocoa treats this like the "Cancel" button if any
                    buttons.iter().position(|b| b.eq_ignore_ascii_case("abbrechen") || b.eq_ignore_ascii_case("cancel")).unwrap_or(0)
                };
            }
        }
        // Fallback: MessageBox with standard buttons.
        let text = if info.is_empty() { message.to_string() } else { format!("{message}\n\n{info}") };
        let (flags, map): (u32, &[i32]) = match buttons.len() {
            1 => (0, &[1]),
            2 => (1, &[1, 2]),
            _ => (3, &[6, 7, 2]),
        };
        let icon = if critical { 0x10 } else { 0 };
        let r = MessageBoxW(h(owner), wide(&text).as_ptr(), wide(title).as_ptr(), flags | icon);
        map.iter().position(|&m| m == r).unwrap_or(0)
    }
}

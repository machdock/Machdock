//! Client for an app's Python brain (`<package> serve`, v1 app sessions over a local
//! WebSocket). Machdock plays the part of the Mac app: it starts the brain (hidden, killed
//! with Machdock), proves it is the owner (HMAC of a per-run token), streams screen frames,
//! runs the command lines the brain sends (through the app's own Windows input backend,
//! `machdock_actor.py`) and forwards everything else to the window.

use crate::pybrain::{BrainInfo, OVERLAY_DIR};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const OWNER_APP_ROLE: &[u8] = b"freefall owner app\n";
const OWNER_BRAIN_ROLE: &[u8] = b"freefall owner brain\n";
/// Longest edge of the frames sent to the brain (its planners expect <= 1280).
const FRAME_MAX: u32 = 1280;

// ---------------------------------------------------------------------------
// Providers and keys
// ---------------------------------------------------------------------------

/// Env vars the brain reads provider keys from (the Mac app's Keychain accounts).
pub const KEY_ENVS: &[&str] = &["OPENROUTER_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GEMINI_API_KEY", "DEEPSEEK_API_KEY"];

/// API keys live in the Windows Credential Manager (the Mac app keeps them in the
/// Keychain), never in a file or a log.
pub mod keys {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Credentials::*;

    fn target(app_id: &str, env: &str) -> Vec<u16> {
        format!("Machdock:{app_id}:{env}").encode_utf16().chain(Some(0)).collect()
    }

    pub fn save(app_id: &str, env: &str, key: &str) -> bool {
        let mut t = target(app_id, env);
        let mut blob = key.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: t.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: std::ptr::null_mut(),
        };
        // SAFETY: all pointers are valid for the duration of the call.
        let ok = unsafe { CredWriteW(&cred, 0) } != 0;
        blob.iter_mut().for_each(|b| *b = 0);
        ok
    }

    pub fn load(app_id: &str, env: &str) -> Option<String> {
        let t = target(app_id, env);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: valid target string; on success `p` points to a system-allocated credential.
        unsafe {
            if CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 || p.is_null() {
                return None;
            }
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const _);
            String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
        }
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("system random generator");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// HMAC-SHA256 (RFC 2104), hex encoded.
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let inner = Sha256::new().chain_update(&ipad).chain_update(msg).finalize();
    let outer = Sha256::new().chain_update(&opad).chain_update(inner).finalize();
    outer.iter().map(|b| format!("{b:02x}")).collect()
}

/// A job object that kills every process in it when Machdock exits (even on a crash).
fn kill_on_close_job() -> Option<isize> {
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: plain Win32 calls with valid pointers; the handle is kept for the process lifetime.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        Some(job as isize)
    }
}

fn job() -> Option<isize> {
    static JOB: std::sync::OnceLock<Option<isize>> = std::sync::OnceLock::new();
    *JOB.get_or_init(kill_on_close_job)
}

pub(crate) fn adopt(child: &Child) {
    if let Some(j) = job() {
        // SAFETY: both handles are valid.
        unsafe { windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(j as _, child.as_raw_handle() as _) };
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(8765)
}

/// Last lines of the brain log, for error messages.
pub fn log_tail(path: &Path, n: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

// ---------------------------------------------------------------------------
// Screen capture (primary monitor, physical pixels)
// ---------------------------------------------------------------------------

pub struct Shot {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Captured area on screen: x, y, w, h (physical pixels).
    pub screen: [i32; 4],
}

pub fn capture_primary() -> Option<Shot> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: standard GDI screen grab; every object is released below.
    let (w, h, bgra) = unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp as _);
        let ok = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY | CAPTUREBLT) != 0;
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, buf.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS) } else { 0 };
        SelectObject(mem, old);
        DeleteObject(bmp as _);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        if lines == 0 {
            return None;
        }
        (w as u32, h as u32, buf)
    };
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for px in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    let img = image::RgbImage::from_raw(w, h, rgb)?;
    let scale = (FRAME_MAX as f32 / w.max(h) as f32).min(1.0);
    let (fw, fh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    let img = if scale < 1.0 { image::imageops::resize(&img, fw, fh, image::imageops::FilterType::Triangle) } else { img };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 72).encode_image(&img).ok()?;
    Some(Shot { jpeg, width: fw, height: fh, screen: [0, 0, w as i32, h as i32] })
}

/// Exe name of the foreground window's process ("chrome", "notepad"), for the brain's
/// app-specific shortcuts.
fn frontmost_app() -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain Win32 queries with valid out-pointers; the process handle is closed.
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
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
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        path.file_stem().map(|s| s.to_string_lossy().to_string())
    }
}

fn key_down(vk: u16) -> bool {
    // SAFETY: plain Win32 call.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

fn held_keys() -> Vec<&'static str> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let mut v = Vec::new();
    for (vk, name) in [(VK_CONTROL, "ctrl"), (VK_MENU, "alt"), (VK_SHIFT, "shift"), (VK_LWIN, "win"), (VK_RWIN, "win"), (VK_LBUTTON, "mouse_left")] {
        if key_down(vk) && !v.contains(&name) {
            v.push(name);
        }
    }
    v
}

// ---------------------------------------------------------------------------
// `open "App"`: start an app by name (Start-menu shortcut or App Paths)
// ---------------------------------------------------------------------------

fn shell_open(target: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file) = (w("open"), w(target));
    // SAFETY: valid null-terminated strings.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}

/// Opens an app by its name. Returns the name it was found under.
pub fn open_app(name: &str) -> Option<String> {
    let want = name.trim().trim_matches('"').to_lowercase();
    if want.is_empty() || want.contains(['\\', '/', ':']) {
        return None;
    }
    let mut dirs = Vec::new();
    if let Some(a) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(a) = std::env::var_os("ProgramData") {
        dirs.push(PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let links: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|d| walkdir::WalkDir::new(d).max_depth(4).into_iter().flatten())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect();
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let found = links.iter().find(|p| stem(p) == want).or_else(|| links.iter().find(|p| stem(p).starts_with(&want)));
    if let Some(lnk) = found {
        if shell_open(&lnk.to_string_lossy()) {
            return lnk.file_stem().map(|s| s.to_string_lossy().to_string());
        }
    }
    // App Paths / PATH: notepad, calc, mspaint, …
    let exe = want.split_whitespace().collect::<Vec<_>>().join("");
    if exe.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && shell_open(&exe) {
        return Some(name.trim().trim_matches('"').to_string());
    }
    None
}

// ---------------------------------------------------------------------------
// The session
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    DryRun,
    Background,
    Guide,
    Drive,
}

impl Mode {
    pub fn wire(self) -> &'static str {
        match self {
            Mode::DryRun => "dry-run",
            Mode::Background => "background",
            Mode::Guide => "guide",
            Mode::Drive => "drive",
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub install_dir: PathBuf,
    pub info: BrainInfo,
    pub app_id: String,
    /// "vendor:model".
    pub provider: String,
    pub mode: Mode,
    /// The user allowed Drive mode (mouse and keyboard) in the window's settings.
    pub drive_consent: bool,
    /// Ask before risky steps (Settings > Safety).
    pub confirmations: bool,
    /// Planner context from the local memory, sent once the session is up.
    pub memory: String,
}

/// How screenshot pixels map to the screen (for points, ink and background input).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geom {
    /// Frame size in pixels (what the model saw).
    pub frame: (u32, u32),
    /// Screen rect in physical pixels: x, y, w, h.
    pub screen: [i32; 4],
}

impl Geom {
    /// Screenshot pixel -> screen pixel.
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        if self.frame.0 == 0 || self.frame.1 == 0 {
            return (x, y);
        }
        let sx = self.screen[2] as f64 / self.frame.0 as f64;
        let sy = self.screen[3] as f64 / self.frame.1 as f64;
        (self.screen[0] as f64 + x * sx, self.screen[1] as f64 + y * sy)
    }
    /// Screenshot length -> screen length.
    pub fn len(&self, d: f64) -> f64 {
        if self.frame.0 == 0 { d } else { d * self.screen[2] as f64 / self.frame.0 as f64 }
    }
}

/// Window -> client.
pub enum Out {
    /// `input.text.append`; `replay`: History's "Replay in Dry-run".
    Text { text: String, replay: bool },
    Stop,
    Confirm { id: String, approved: bool },
    /// Start a new session in another mode (the brain keeps running).
    SetMode { mode: Mode, consent: bool },
    /// One push-to-talk chunk: PCM16, 24 kHz, mono (media kind 2).
    Audio(Vec<u8>),
    /// End of a push to talk; `pointer` in screen pixels.
    AudioEnd { pointer: (i32, i32) },
    LiveStart { speak: bool },
    LiveStop,
    Memory(String),
    AnswerInsert(String),
}

/// Client -> window.
#[derive(Debug)]
pub enum In {
    Starting(String),
    Connected { provider: String, session: String },
    /// The brain could not be started or the connection broke (German text).
    Failed(String),
    /// A v1 event from the brain: (type, data).
    Event(String, Value),
    /// A command line the brain sent (before it runs).
    CommandStarted { cmd_id: String, line: String, mode: String, target: Option<(f64, f64)>, geom: Geom },
    /// A command line the brain sent and what happened to it.
    Command { cmd_id: String, line: String, mode: String, ran: bool, error: Option<String>, via: &'static str },
}

pub struct Client {
    tx: Sender<Out>,
    pub geom: std::sync::Arc<std::sync::Mutex<Geom>>,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Client {
    pub fn start(cfg: Config, to_ui: Sender<In>, wake: impl Fn() + Send + 'static) -> Client {
        let (tx, rx) = channel();
        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let geom = std::sync::Arc::new(std::sync::Mutex::new(Geom::default()));
        let sd = shutdown.clone();
        let g2 = geom.clone();
        let thread = std::thread::spawn(move || {
            let send = |m: In| {
                let _ = to_ui.send(m);
                wake();
            };
            if let Err(e) = run_session(&cfg, &rx, &sd, &send, &g2) {
                send(In::Failed(e));
            }
        });
        Client { tx, geom, shutdown, thread: Some(thread) }
    }

    pub fn send(&self, m: Out) {
        let _ = self.tx.send(m);
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Brain {
    child: Child,
    port: u16,
    /// Kept open: the brain exits when it closes (FREEFALL_EXIT_WITH_APP).
    _stdin: Option<ChildStdin>,
}

impl Drop for Brain {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // A killed brain cannot remove its control endpoint file (~/.freefall/control-<port>.json).
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let _ = std::fs::remove_file(PathBuf::from(home).join(".freefall").join(format!("control-{}.json", self.port)));
        }
    }
}

pub fn log_path(install_dir: &Path) -> PathBuf {
    install_dir.join("brain.log")
}

fn start_brain(cfg: &Config, port: u16, token: &str) -> Result<Brain, String> {
    let python = cfg.install_dir.join(&cfg.info.python);
    if !python.is_file() {
        return Err(format!("Python is missing: {}. Install the app again.", python.display()));
    }
    let log = std::fs::File::create(log_path(&cfg.install_dir)).map_err(|e| format!("brain.log: {e}"))?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&python);
    cmd.args(["-m", &cfg.info.package, "serve", "--host", "127.0.0.1", "--port", &port.to_string(), "--app-provider", &cfg.provider])
        .current_dir(&cfg.install_dir)
        .env("FREEFALL_OWNER_TOKEN", token)
        .env("FREEFALL_EXIT_WITH_APP", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUNBUFFERED", "1")
        .stdin(Stdio::piped())
        .stdout(log)
        .stderr(log2)
        .creation_flags(CREATE_NO_WINDOW);
    // Keys come from the Credential Manager and go only into the brain's environment,
    // like the Mac app passes Keychain items. FREEFALL_APP_KEYS lists the names only.
    let mut names = Vec::new();
    for &env in KEY_ENVS {
        cmd.env_remove(env);
        if let Some(k) = keys::load(&cfg.app_id, env) {
            cmd.env(env, k);
            names.push(env);
        }
    }
    cmd.env("FREEFALL_APP_KEYS", names.join(","));
    let mut child = cmd.spawn().map_err(|e| format!("Python did not start: {e}"))?;
    adopt(&child);
    let stdin = child.stdin.take();
    Ok(Brain { child, port, _stdin: stdin })
}

type Ws = tungstenite::WebSocket<TcpStream>;

fn connect(port: u16) -> Option<Ws> {
    let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).ok()?;
    stream.set_nodelay(true).ok();
    let url = format!("ws://127.0.0.1:{port}/v1/session");
    let (ws, _) = tungstenite::client::client(url, stream).ok()?;
    Some(ws)
}

/// Read with a timeout: Ok(None) when nothing arrived.
fn read_msg(ws: &mut Ws) -> Result<Option<tungstenite::Message>, tungstenite::Error> {
    match ws.read() {
        Ok(m) => Ok(Some(m)),
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
        Err(e) => Err(e),
    }
}

fn event(kind: &str, data: Value) -> tungstenite::Message {
    tungstenite::Message::text(json!({ "type": kind, "data": data }).to_string())
}

/// Runs command lines in a helper process with the app's own Windows input backend.
struct Actor {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Actor {
    fn start(cfg: &Config) -> Result<Actor, String> {
        let python = cfg.install_dir.join(&cfg.info.python);
        let script = cfg.install_dir.join(OVERLAY_DIR).join("machdock_actor.py");
        let mut child = Command::new(python)
            .arg("-u")
            .arg(&script)
            .current_dir(&cfg.install_dir)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("The input helper did not start: {e}"))?;
        adopt(&child);
        let stdin = child.stdin.take().ok_or("stdin")?;
        let mut out = BufReader::new(child.stdout.take().ok_or("stdout")?);
        let mut first = String::new();
        out.read_line(&mut first).map_err(|e| e.to_string())?;
        if !first.contains("ready") {
            return Err("The input helper did not answer.".into());
        }
        Ok(Actor { child, stdin, out, next: 1 })
    }

    fn call(&mut self, mut req: Value) -> Result<Value, String> {
        req["id"] = json!(self.next);
        self.next += 1;
        writeln!(self.stdin, "{req}").map_err(|e| e.to_string())?;
        self.stdin.flush().map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.out.read_line(&mut line).map_err(|e| e.to_string())?;
        serde_json::from_str(&line).map_err(|_| "The input helper quit".to_string())
    }
}

impl Drop for Actor {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// One `computer.commands` item to run (off the socket thread).
struct Job {
    cmd_id: String,
    line: String,
    mode: String,
    frame: (u32, u32),
    screen: [i32; 4],
    /// Screen point the brain resolved for this line (screenshot pixels).
    target: Option<(f64, f64)>,
    /// `copy` lines: the PNG the brain cut from the frame (base64).
    png: Option<String>,
}

struct JobDone {
    cmd_id: String,
    line: String,
    mode: String,
    ran: bool,
    error: Option<String>,
    observed: Option<Value>,
    via: &'static str,
}

/// Executes jobs one after another (the brain sends lines in order and waits for each).
fn actor_thread(cfg_python: Config, jobs: Receiver<Option<Job>>, done: Sender<JobDone>) {
    let mut actor: Option<Actor> = None;
    for job in jobs {
        let Some(job) = job else {
            // release request (stop): let go of every held key and button
            if let Some(a) = actor.as_mut() {
                let _ = a.call(json!({ "release": true }));
            }
            continue;
        };
        let verb = job.line.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let mut r = JobDone { cmd_id: job.cmd_id, line: job.line.clone(), mode: job.mode.clone(), ran: false, error: None, observed: None, via: "dry-run" };
        if verb == "copy" && job.mode != "dry-run" && job.mode != "guide" {
            // The brain cut the picture from the frame; the client only puts it on the clipboard.
            r.via = "clipboard";
            match job.png.as_deref().and_then(crate::freefall::sys::base64_decode) {
                Some(png) if crate::freefall::sys::set_png(&png) => r.ran = true,
                _ => r.error = Some("bad_command: nothing to copy in that region".into()),
            }
        } else if job.mode == "guide" {
            // Guide explains, points and draws (the window shows it); nothing is executed.
            r.via = "overlay";
        } else if job.mode == "background" {
            r.via = "background";
            let geom = Geom { frame: job.frame, screen: job.screen };
            if verb == "open" {
                let name = job.line[4..].trim();
                match open_app(name) {
                    Some(n) => {
                        r.ran = true;
                        r.observed = Some(json!({ "opened_app": n }));
                    }
                    None => r.error = Some("open_not_found".into()),
                }
            } else {
                match crate::freefall::bg::run(&job.line, job.target, &geom) {
                    Ok(()) => r.ran = true,
                    Err(e) => r.error = Some(e),
                }
            }
        } else if job.mode != "drive" {
            // Dry-run shows the line: nothing is executed.
        } else if verb == "open" {
            let name = job.line[4..].trim();
            match open_app(name) {
                Some(n) => {
                    r.ran = true;
                    r.observed = Some(json!({ "opened_app": n }));
                }
                None => r.error = Some("open_not_found".into()),
            }
        } else {
            r.via = "drive";
            if actor.is_none() {
                match Actor::start(&cfg_python) {
                    Ok(a) => actor = Some(a),
                    Err(e) => r.error = Some(e),
                }
            }
            if let Some(a) = actor.as_mut() {
                let req = json!({ "line": job.line, "frame": [job.frame.0, job.frame.1], "screen": job.screen });
                match a.call(req) {
                    Ok(v) => {
                        r.ran = v["ok"].as_bool() == Some(true);
                        r.error = v["error"].as_str().map(str::to_string);
                    }
                    Err(e) => {
                        r.error = Some(e);
                        actor = None;
                    }
                }
            }
        }
        if done.send(r).is_err() {
            break;
        }
    }
}

fn run_session(
    cfg: &Config,
    rx: &Receiver<Out>,
    shutdown: &std::sync::atomic::AtomicBool,
    send: &dyn Fn(In),
    geom: &std::sync::Mutex<Geom>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering::Relaxed;
    send(In::Starting("Starting the brain".to_string()));
    let token = random_hex(32);
    let port = free_port();
    let mut brain = start_brain(cfg, port, &token)?;

    // Wait for the brain to listen (first start compiles the Python files).
    let t0 = Instant::now();
    loop {
        if shutdown.load(Relaxed) {
            return Ok(());
        }
        if let Ok(Some(status)) = brain.child.try_wait() {
            return Err(format!(
                "The brain quit (code {}).\n\n{}",
                status.code().unwrap_or(-1),
                log_tail(&log_path(&cfg.install_dir), 8)
            ));
        }
        if TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok() {
            break;
        }
        if t0.elapsed() > Duration::from_secs(90) {
            return Err(format!("The brain does not answer.\n\n{}", log_tail(&log_path(&cfg.install_dir), 8)));
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    let (job_tx, job_rx) = channel::<Option<Job>>();
    let (done_tx, done_rx) = channel::<JobDone>();
    let cfg2 = cfg.clone();
    std::thread::spawn(move || actor_thread(cfg2, job_rx, done_tx));

    let (mut mode, mut consent) = (cfg.mode, cfg.drive_consent);
    loop {
        let mut ws = connect(port).ok_or_else(|| "Could not connect to the brain.".to_string())?;
        match session(cfg, mode, consent, &token, &mut ws, &mut brain, rx, shutdown, send, &job_tx, &done_rx, geom)? {
            Some((m, c)) => {
                let _ = ws.close(None);
                let _ = ws.flush();
                (mode, consent) = (m, c);
                send(In::Starting("Connecting".into()));
            }
            None => return Ok(()),
        }
    }
}

/// One v1 session. Ok(Some(..)): the window asked for another mode; Ok(None): shut down.
#[allow(clippy::too_many_arguments)]
fn session(
    cfg: &Config,
    mode: Mode,
    consent: bool,
    token: &str,
    ws: &mut Ws,
    brain: &mut Brain,
    rx: &Receiver<Out>,
    shutdown: &std::sync::atomic::AtomicBool,
    send: &dyn Fn(In),
    job_tx: &Sender<Option<Job>>,
    done_rx: &Receiver<JobDone>,
    geom: &std::sync::Mutex<Geom>,
) -> Result<Option<(Mode, bool)>, String> {
    use std::sync::atomic::Ordering::Relaxed;

    // session.create with the owner proof (the token itself never crosses the socket).
    let nonce = random_hex(24);
    let proof = hmac_sha256_hex(token.as_bytes(), &[OWNER_APP_ROLE, nonce.as_bytes()].concat());
    let expected = hmac_sha256_hex(token.as_bytes(), &[OWNER_BRAIN_ROLE, nonce.as_bytes()].concat());
    let create = session_create(mode, consent, cfg.confirmations, &nonce, &proof);
    ws.send(event("session.create", create)).map_err(|e| format!("Could not connect to the brain: {e}"))?;
    let _ = ws.get_mut().set_read_timeout(Some(Duration::from_millis(30)));

    let clock = Instant::now();
    let now = || clock.elapsed().as_secs_f64();
    let mut seq: u32 = 0;
    let mut last_frame = Instant::now() - Duration::from_secs(10);
    let mut last_state = Instant::now() - Duration::from_secs(10);
    let mut frame_geom = ((0u32, 0u32), [0i32; 4]);
    let mut working = false;
    let mut esc_was_down = false;
    let mut last_esc: Option<Instant> = None;
    let mut verified = false;
    let mut audio_seq: u32 = 0;
    // Command ids sent to the actor and not answered yet (for computer.input.nack).
    let mut in_flight: Vec<String> = Vec::new();

    loop {
        if shutdown.load(Relaxed) {
            let _ = ws.close(None);
            let _ = ws.flush();
            return Ok(None);
        }
        if let Ok(Some(status)) = brain.child.try_wait() {
            return Err(format!(
                "The brain quit unexpectedly (code {}).\n\n{}",
                status.code().unwrap_or(-1),
                log_tail(&log_path(&cfg.install_dir), 8)
            ));
        }

        // Window -> brain.
        while let Ok(m) = rx.try_recv() {
            let msg = match m {
                Out::Text { text, replay } => {
                    let mut d = json!({ "text": text });
                    if replay {
                        d["replay"] = json!(true);
                    }
                    event("input.text.append", d)
                }
                Out::Stop => {
                    let _ = job_tx.send(None);
                    event("computer.input.nack", nack("escape", &in_flight))
                }
                Out::Audio(pcm) => {
                    audio_seq = audio_seq.wrapping_add(1);
                    tungstenite::Message::binary(media_frame(2, now(), audio_seq, &pcm))
                }
                Out::AudioEnd { pointer } => event("input.audio.end", json!({ "pointer": { "x": pointer.0, "y": pointer.1 } })),
                Out::LiveStart { speak } => event("live.start", json!({ "speak": speak })),
                Out::LiveStop => event("live.stop", json!({})),
                Out::Memory(t) => event("memory.set", json!({ "text": t.chars().take(2000).collect::<String>() })),
                Out::AnswerInsert(t) => event("answer.insert", json!({ "text": t })),
                Out::Confirm { id, approved } => event("confirm.reply", json!({ "confirm_id": id, "approved": approved })),
                Out::SetMode { mode, consent } => {
                    let _ = job_tx.send(None);
                    return Ok(Some((mode, consent)));
                }
            };
            ws.send(msg).map_err(|e| format!("Connection lost: {e}"))?;
        }

        // Finished command lines -> brain.
        while let Ok(d) = done_rx.try_recv() {
            in_flight.retain(|c| c != &d.cmd_id);
            let mut r = json!({ "cmd_id": d.cmd_id, "ok": d.error.is_none(), "at": now() });
            if let Some(e) = &d.error {
                r["error"] = json!(e);
            }
            if let Some(o) = d.observed {
                r["observed"] = o;
            }
            ws.send(event("computer.command.results", json!({ "results": [r] }))).map_err(|e| format!("Connection lost: {e}"))?;
            send(In::Command { cmd_id: d.cmd_id, line: d.line, mode: d.mode, ran: d.ran, error: d.error, via: d.via });
        }

        // Screen frames: one per second, two while a task runs. They stay on this PC
        // until a task sends one to the model the user picked.
        let every = if working { Duration::from_millis(500) } else { Duration::from_millis(1000) };
        if verified && last_frame.elapsed() >= every {
            last_frame = Instant::now();
            if let Some(shot) = capture_primary() {
                seq = seq.wrapping_add(1);
                let msg = media_frame(1, now(), seq, &shot.jpeg);
                ws.send(tungstenite::Message::binary(msg)).map_err(|e| format!("Connection lost: {e}"))?;
                let scale = shot.screen[2] as f64 / shot.width as f64;
                ws.send(event(
                    "media.frame.meta",
                    json!({ "seq": seq, "width": shot.width, "height": shot.height, "display": 0, "scale": scale, "captured": now() }),
                ))
                .map_err(|e| format!("Connection lost: {e}"))?;
                frame_geom = ((shot.width, shot.height), shot.screen);
                if let Ok(mut g) = geom.lock() {
                    *g = Geom { frame: frame_geom.0, screen: frame_geom.1 };
                }
            }
        }
        if verified && last_state.elapsed() >= Duration::from_millis(1000) {
            last_state = Instant::now();
            let (px, py) = cursor_pos();
            let mut st = json!({ "held": held_keys(), "pointer": { "x": px, "y": py } });
            if let Some(app) = frontmost_app() {
                st["frontmost_app"] = json!(app);
            }
            ws.send(event("client.state", st)).map_err(|e| format!("Connection lost: {e}"))?;
        }

        // Esc twice within a second stops the agent (like the Mac app).
        if working {
            let down = key_down(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE);
            if down && !esc_was_down {
                if last_esc.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
                    let _ = job_tx.send(None);
                    ws.send(event("computer.input.nack", nack("escape", &in_flight))).map_err(|e| format!("Connection lost: {e}"))?;
                    in_flight.clear();
                    last_esc = None;
                } else {
                    last_esc = Some(Instant::now());
                }
            }
            esc_was_down = down;
        }

        // Brain -> window.
        let msg = match read_msg(ws) {
            Ok(Some(m)) => m,
            Ok(None) => continue,
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Err("The brain closed the connection.".into());
            }
            Err(e) => return Err(format!("Lost the connection to the brain: {e}")),
        };
        let tungstenite::Message::Text(text) = msg else { continue };
        let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
        let kind = v["type"].as_str().unwrap_or("").to_string();
        let data = v["data"].clone();
        match kind.as_str() {
            "session.created" => {
                // The brain proves it holds the same token: it is the one we started.
                if data["owner_proof"].as_str() != Some(expected.as_str()) {
                    return Err("The brain did not prove it is the one Freefall started, so the connection was closed.".into());
                }
                verified = true;
                if !cfg.memory.is_empty() {
                    ws.send(event("memory.set", json!({ "text": cfg.memory.chars().take(2000).collect::<String>() })))
                        .map_err(|e| format!("Connection lost: {e}"))?;
                }
                send(In::Connected { provider: data["provider"].as_str().unwrap_or("").to_string(), session: data["session"].as_str().unwrap_or("").to_string() });
            }
            "computer.label.updated" => {
                let l = data["label"].as_str().unwrap_or("");
                working = !matches!(l, "Listening" | "Paused");
            }
            "computer.commands" => {
                for item in data["cmds"].as_array().cloned().unwrap_or_default() {
                    let target = match (item["target"]["x"].as_f64(), item["target"]["y"].as_f64()) {
                        (Some(x), Some(y)) => Some((x, y)),
                        _ => None,
                    };
                    let job = Job {
                        cmd_id: item["cmd_id"].as_str().unwrap_or("").to_string(),
                        line: item["line"].as_str().unwrap_or("").to_string(),
                        mode: item["mode"].as_str().unwrap_or("dry-run").to_string(),
                        frame: frame_geom.0,
                        screen: frame_geom.1,
                        target,
                        png: item["image"]["png"].as_str().map(str::to_string),
                    };
                    send(In::CommandStarted {
                        cmd_id: job.cmd_id.clone(),
                        line: job.line.clone(),
                        mode: job.mode.clone(),
                        target,
                        geom: Geom { frame: job.frame, screen: job.screen },
                    });
                    in_flight.push(job.cmd_id.clone());
                    let _ = job_tx.send(Some(job));
                }
                continue;
            }
            "ax.query" => {
                // No accessibility tree on this client: answer at once so nothing waits.
                let reply = json!({ "query_id": data["query_id"], "windows": [], "elements": [], "frame": [frame_geom.0.0, frame_geom.0.1] });
                ws.send(event("ax.result", reply)).map_err(|e| format!("Connection lost: {e}"))?;
                continue;
            }
            _ => {}
        }
        send(In::Event(kind, data));
    }
}

/// The `session.create` payload (protocol/freefall-protocol.v1.json SessionCreate).
fn session_create(mode: Mode, consent: bool, confirmations: bool, nonce: &str, proof: &str) -> Value {
    let [x, y, w, h] = virtual_primary();
    json!({
        "client": format!("Freefall for Windows (Machdock {})", env!("CARGO_PKG_VERSION")),
        "modes": ["dry-run", "background", "guide", "drive"],
        "mode": mode.wire(),
        "platform": "windows",
        "input_backend": match mode { Mode::Drive => "sendinput", Mode::Background => "postmessage", _ => "dry-run" },
        "displays": [{ "id": 0, "width_pt": w, "height_pt": h, "scale": 1.0, "origin": [x, y] }],
        "capabilities": ["live"],
        "capture": "screen",
        "drive_consent": consent,
        "confirmations": confirmations,
        "owner_nonce": nonce,
        "owner_proof": proof,
    })
}

/// `computer.input.nack` with every command still running.
fn nack(scope: &str, in_flight: &[String]) -> Value {
    json!({ "scope": scope, "cmd_ids": in_flight, "released": [] })
}

/// A binary media frame: header `>BdI` (kind, ts, seq), then the payload.
fn media_frame(kind: u8, ts: f64, seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(13 + payload.len());
    msg.push(kind);
    msg.extend_from_slice(&ts.to_be_bytes());
    msg.extend_from_slice(&seq.to_be_bytes());
    msg.extend_from_slice(payload);
    msg
}

/// The primary monitor in physical pixels: x, y, w, h.
fn virtual_primary() -> [i32; 4] {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: plain Win32 calls.
    unsafe { [0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)] }
}

fn cursor_pos() -> (i32, i32) {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    // SAFETY: out-pointer.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) };
    (p.x, p.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_create_matches_schema() {
        let v = session_create(Mode::Background, false, true, &"a".repeat(48), "p");
        let d = &v["displays"][0];
        for k in ["id", "width_pt", "height_pt", "scale", "origin"] {
            assert!(d.get(k).is_some(), "display lacks {k}");
        }
        assert!(d["id"].is_i64());
        assert_eq!(d.as_object().unwrap().len(), 5);
        assert_eq!(v["mode"], "background");
        assert!(v["modes"].as_array().unwrap().iter().any(|m| m == "background"));
        assert_eq!(v["platform"], "windows");
    }

    #[test]
    fn nack_has_required_fields() {
        let v = nack("escape", &["c1".to_string()]);
        assert_eq!(v["scope"], "escape");
        assert_eq!(v["cmd_ids"][0], "c1");
        assert!(v["released"].as_array().unwrap().is_empty());
    }

    #[test]
    fn media_header_is_big_endian() {
        let f = media_frame(2, 1.5, 7, &[1, 2]);
        assert_eq!(f[0], 2);
        assert_eq!(&f[1..9], &1.5f64.to_be_bytes());
        assert_eq!(&f[9..13], &[0, 0, 0, 7]);
        assert_eq!(&f[13..], &[1, 2]);
    }

    #[test]
    fn geom_maps_frame_to_screen() {
        let g = Geom { frame: (1280, 720), screen: [0, 0, 2560, 1440] };
        assert_eq!(g.to_screen(640.0, 360.0), (1280.0, 720.0));
        assert_eq!(g.len(10.0), 20.0);
    }

    #[test]
    fn hmac_matches_rfc4231() {
        // RFC 4231 test case 2.
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn key_envs_cover_the_keyed_providers() {
        for p in crate::freefall::state::PROVIDERS {
            if let Some(env) = p.key_account {
                assert!(KEY_ENVS.contains(&env), "{env}");
            }
        }
    }
}

//! Machdock user interface, built on rust-glass (GPU-rendered Liquid Glass).

use crate::model::*;
use crate::i18n::tr;
use crate::{coreapp, dmg, install, oss, update, winget};
use rust_glass::context::HostCommand;
use rust_glass::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

#[path = "ui_airdrop.rs"]
mod airdrop_page;
#[path = "ui_discover.rs"]
mod discover_page;
#[path = "ui_dock.rs"]
mod dock_page;

const GREEN: Color = Color::GREEN;
const ORANGE: Color = Color::ORANGE;
const RED: Color = Color::RED;
const MARGIN: f32 = 14.0;
const SIDEBAR_W: f32 = 232.0;
/// Set for screenshots without a window: nothing then goes to the network on its own.
static HEADLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--dock") {
        return dock_page::run();
    }
    if args.first().is_some_and(|a| a == "--ui-shot") {
        return airdrop_page::shot(args.get(1).map_or("", String::as_str));
    }

    // `machdock.exe --uninstall <id>` (called from Windows "Apps & Features").
    if args.first().is_some_and(|a| a == "--uninstall") {
        if let Some(id) = args.get(1) {
            let yes = rfd::MessageDialog::new()
                .set_title("Machdock")
                .set_description(crate::tf!("„{}“ wirklich deinstallieren?", id))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if yes == rfd::MessageDialogResult::Yes {
                let msg = match install::uninstall(id) {
                    Ok(()) => tr("Deinstalliert.").to_string(),
                    Err(e) => crate::tf!("Fehler: {}", format!("{e:#}")),
                };
                rfd::MessageDialog::new().set_title("Machdock").set_description(msg).show();
            }
        }
        return Ok(());
    }

    if args.first().is_some_and(|a| a == "--uninstall-self") {
        let yes = rfd::MessageDialog::new()
            .set_title(tr("Machdock deinstallieren"))
            .set_description(tr("Machdock wirklich von diesem PC entfernen?"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if yes == rfd::MessageDialogResult::Yes {
            let n = install::list_installed().len();
            let with_apps = n > 0
                && rfd::MessageDialog::new()
                    .set_title(tr("Machdock deinstallieren"))
                    .set_description(crate::tf!("Sollen auch die {} mit Machdock installierten Apps entfernt werden?", n))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
            let msg = match install::uninstall_self(with_apps) {
                Ok(()) => tr("Machdock wurde entfernt.").to_string(),
                Err(e) => crate::tf!("Fehler: {}", format!("{e:#}")),
            };
            rfd::MessageDialog::new().set_title("Machdock").set_description(msg).show();
        }
        return Ok(());
    }

    // Started as the setup program (`Machdock-Setup.exe`, or `--setup`): install and open the installed copy.
    if install::is_setup_start(&args) && !install::is_running_installed() {
        let silent = args.iter().any(|a| a == "--silent");
        let text = crate::tf!(
            "Machdock {} auf diesem PC installieren?\n\nMachdock kommt nach {}, ins Startmenü und in die Windows-Einstellungen unter „Installierte Apps“ (dort lässt es sich wieder entfernen). DMG-Dateien öffnen sich danach mit Machdock. Administratorrechte braucht es nicht.",
            env!("CARGO_PKG_VERSION"),
            install::self_install_dir().display()
        );
        if !silent && rfd::MessageDialog::new().set_title(tr("Machdock installieren")).set_description(text).set_buttons(rfd::MessageButtons::OkCancel).show() != rfd::MessageDialogResult::Ok {
            return Ok(());
        }
        match install::install_self() {
            Ok(exe) => {
                if !silent {
                    let _ = std::process::Command::new(exe).spawn();
                }
            }
            Err(e) => {
                if silent {
                    std::process::exit(1);
                }
                rfd::MessageDialog::new()
                    .set_title(tr("Machdock installieren"))
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(crate::tf!("Die Installation ist fehlgeschlagen:\n{}\n\nLäuft Machdock noch? Dann bitte schliessen und noch einmal versuchen.", format!("{e:#}")))
                    .show();
            }
        }
        return Ok(());
    }

    let initial_file = args.into_iter().find(|a| !a.starts_with("--")).map(PathBuf::from);

    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let i = i.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8();
        rust_glass::app::WindowIcon { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let options = Options {
        title: "Machdock".into(),
        size: (1120.0, 740.0),
        min_size: (820.0, 560.0),
        icon,
        title_bar_follows_theme: true,
        ..Default::default()
    };
    rust_glass::run(options, MachdockApp::new(initial_file))
}

// ---------------------------------------------------------------------------
// Settings persisted between runs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    appearance: Appearance,
    glass_tint: f32,
    reduce_transparency: bool,
    /// AirDrop was on when Machdock was last closed.
    airdrop_on: bool,
    /// The name other devices see; empty = the PC's name.
    airdrop_name: String,
    /// Text and links that arrive by AirDrop go to the clipboard.
    airdrop_clipboard: bool,
    /// Look for a new version once a day.
    auto_update: bool,
    /// When that was last done, in seconds since 1970.
    update_checked: u64,
    /// Language code of the interface; empty = the language of Windows.
    language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { appearance: Appearance::System, glass_tint: 0.35, reduce_transparency: false, airdrop_on: false, airdrop_name: String::new(), airdrop_clipboard: true, auto_update: true, update_checked: 0, language: String::new() }
    }
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let new = base.join("Machdock").join("settings.json");
    // the program had another name up to 2.1; take its settings along once
    if !new.exists() {
        let old = base.join(concat!("Win", "Mac")).join("settings.json");
        if old.exists() {
            let _ = std::fs::create_dir_all(base.join("Machdock"));
            let _ = std::fs::copy(&old, &new);
        }
    }
    new
}

/// A path as the interface shows it. For pictures (`MACHDOCK_DEMO`) the user's own folders are replaced.
pub fn shown_path(p: &Path) -> String {
    if std::env::var_os("MACHDOCK_DEMO").is_none() {
        return p.display().to_string();
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("C:\\Machdock\\{name}")
}

/// The language code chosen in the settings; empty when Machdock follows Windows.
pub fn language_setting() -> String {
    load_settings().language
}

fn load_settings() -> Settings {
    std::fs::read(settings_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_settings(s: &Settings) {
    let p = settings_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(b) = serde_json::to_vec_pretty(s) {
        let _ = std::fs::write(p, b);
    }
}

/// Windows "apps use dark mode" setting.
pub(crate) fn system_dark() -> bool {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

enum Msg {
    Progress(Progress),
    Opened(Result<OpenedImage, String>),
    Installed(Result<InstalledApp, String>),
    Winget(String, Result<Vec<WingetPackage>, String>),
    /// Repo looked up on GitHub and its Windows build, if any.
    Oss(String, Result<Option<oss::WindowsAsset>, String>),
    /// An official installer was downloaded and started (or failed).
    Official(Result<String, String>),
    /// A Mac app from the suggestions was downloaded (or not).
    Fetched(Result<PathBuf, String>),
    /// GitHub was asked for a newer Machdock.
    UpdateFound(Result<Option<update::Update>, String>),
    /// The new Machdock is in place (the program to start) or not.
    Updated(Result<PathBuf, String>),
}

/// Where Machdock's own update stands.
#[derive(Default)]
enum UpdateState {
    #[default]
    Unknown,
    Checking,
    UpToDate,
    Found(update::Update),
    Installing,
    /// In place; the program to start again.
    Ready(PathBuf),
    Failed(String),
}

const PAGE_OPEN: usize = 0;
const PAGE_LIBRARY: usize = 1;
const PAGE_DISCOVER: usize = 2;
const PAGE_AIRDROP: usize = 3;
const PAGE_SETTINGS: usize = 4;

struct MachdockApp {
    page: usize,
    settings: Settings,
    system_dark: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    waker: Option<rust_glass::context::Waker>,
    busy: Option<String>,
    progress: Option<f32>,
    pending_open: Option<PathBuf>,
    opened: Option<OpenedImage>,
    selected: usize,
    show_plist: bool,
    images: HashMap<PathBuf, ImageId>,
    wallpaper: Option<(ImageId, bool)>,
    winget_results: HashMap<String, Result<Vec<WingetPackage>, String>>,
    winget_loading: Option<String>,
    /// repo -> GitHub answer; `None` while the lookup runs.
    oss_results: HashMap<String, Option<Result<Option<oss::WindowsAsset>, String>>>,
    installed: Vec<InstalledApp>,
    apps_dir: PathBuf,
    seven_zip: Option<PathBuf>,
    winget_ok: bool,
    java: Option<PathBuf>,
    dmg_assoc: bool,
    self_installed: bool,
    update: UpdateState,
    electron_override: String,
    error: Option<String>,
    error_open: bool,
    confirm_uninstall: Option<String>,
    confirm_open: bool,
    ad: airdrop_page::AirDropUi,
    disc: discover_page::DiscoverUi,
}

impl MachdockApp {
    fn new(initial_file: Option<PathBuf>) -> Self {
        let (tx, rx) = channel();
        Self {
            page: PAGE_OPEN,
            settings: load_settings(),
            system_dark: system_dark(),
            tx,
            rx,
            waker: None,
            busy: None,
            progress: None,
            pending_open: initial_file,
            opened: None,
            selected: 0,
            show_plist: false,
            images: HashMap::new(),
            wallpaper: None,
            winget_results: HashMap::new(),
            winget_loading: None,
            oss_results: HashMap::new(),
            installed: install::list_installed(),
            seven_zip: dmg::find_7zip(),
            apps_dir: install::apps_root(),
            winget_ok: winget::available(),
            java: install::find_java(),
            dmg_assoc: install::is_dmg_associated(),
            self_installed: install::is_running_installed(),
            update: UpdateState::Unknown,
            electron_override: String::new(),
            error: None,
            error_open: false,
            confirm_uninstall: None,
            confirm_open: false,
            ad: Default::default(),
            disc: Default::default(),
        }
    }

    fn dark(&self) -> bool {
        match self.settings.appearance {
            Appearance::System => self.system_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }

    // ---- background tasks -------------------------------------------------

    fn spawn<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce(&dyn Fn(Progress)) -> Msg + Send + 'static,
    {
        self.busy = Some(label.to_string());
        self.progress = None;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let ptx = tx.clone();
            let pw = waker.clone();
            let report = move |p: Progress| {
                let _ = ptx.send(Msg::Progress(p));
                if let Some(w) = &pw {
                    w.wake();
                }
            };
            let msg = f(&report);
            let _ = tx.send(msg);
            if let Some(w) = &waker {
                w.wake();
            }
        });
    }

    fn open_path(&mut self, path: PathBuf) {
        if self.busy.is_some() {
            return;
        }
        self.page = PAGE_OPEN;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.spawn(&crate::tf!("Öffne {} …", name), move |progress| {
            Msg::Opened(dmg::open(&path, progress).map_err(|e| format!("{e:#}")))
        });
    }

    fn start_install(&mut self, app: AppInfo) {
        self.spawn(&crate::tf!("Installiere {} …", app.name), move |progress| {
            Msg::Installed(install::install(&app, progress).map_err(|e| format!("{e:#}")))
        });
    }

    fn start_winget(&mut self, name: String) {
        self.winget_loading = Some(name.clone());
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let r = winget::search(&name).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Winget(name, r));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    /// Asks GitHub once per repo for an official Windows build (metadata only).
    fn start_oss(&mut self, app: &AppInfo) {
        let Some(repo) = oss::find_repo(app) else { return };
        if matches!(self.oss_results.get(&repo), Some(None | Some(Ok(_)))) {
            return;
        }
        self.oss_results.insert(repo.clone(), None);
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let r = oss::lookup(&repo).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Oss(repo, r));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn start_update_check(&mut self) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Installing | UpdateState::Ready(_)) {
            return;
        }
        self.update = UpdateState::Checking;
        self.settings.update_checked = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        save_settings(&self.settings);
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateFound(update::check().map_err(|e| format!("{e:#}"))));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn start_update(&mut self, u: update::Update) {
        self.update = UpdateState::Installing;
        self.spawn(&crate::tf!("Lade Machdock {} …", u.version), move |progress| Msg::Updated(update::install(&u, progress).map_err(|e| format!("{e:#}"))));
    }

    fn start_official(&mut self, asset: oss::WindowsAsset) {
        self.spawn(&crate::tf!("Lade {} …", asset.name), move |progress| {
            let r = oss::download(&asset, &install::cache_dir().join("installer"), progress).and_then(|p| oss::launch_installer(&p));
            Msg::Official(r.map(|()| asset.name.clone()).map_err(|e| format!("{e:#}")))
        });
    }

    fn show_error(&mut self, e: impl Into<String>) {
        self.error = Some(e.into());
        self.error_open = true;
    }

    fn poll(&mut self, ctx: &mut Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Progress(Progress::Status(s)) => self.busy = Some(s),
                Msg::Progress(Progress::Fraction(f)) => self.progress = Some(f.clamp(0.0, 1.0)),
                Msg::Opened(r) => {
                    self.busy = None;
                    self.progress = None;
                    match r {
                        Ok(img) => {
                            self.selected = 0;
                            self.show_plist = false;
                            self.electron_override.clear();
                            // Apps whose Mac code can't run: look for an official Windows build.
                            for a in &img.apps {
                                if matches!(a.kind.support(), Support::Runtime | Support::Unsupported) {
                                    self.start_oss(a);
                                }
                            }
                            self.opened = Some(img);
                        }
                        Err(e) => self.show_error(e),
                    }
                }
                Msg::Installed(r) => {
                    self.busy = None;
                    self.progress = None;
                    match r {
                        Ok(app) => {
                            ctx.toast(Some(Icon::Check), crate::tf!("{} ist installiert – im Startmenü unter „Machdock“.", app.name));
                            self.installed = install::list_installed();
                        }
                        Err(e) => self.show_error(e),
                    }
                }
                Msg::Winget(name, r) => {
                    if self.winget_loading.as_deref() == Some(name.as_str()) {
                        self.winget_loading = None;
                    }
                    self.winget_results.insert(name, r);
                }
                Msg::Oss(repo, r) => {
                    self.oss_results.insert(repo, Some(r));
                }
                Msg::UpdateFound(r) => {
                    self.update = match r {
                        Ok(Some(u)) => {
                            ctx.toast(Some(Icon::Download), crate::tf!("Machdock {} ist da. Du findest es in den Einstellungen.", u.version));
                            UpdateState::Found(u)
                        }
                        Ok(None) => UpdateState::UpToDate,
                        Err(e) => UpdateState::Failed(e),
                    };
                }
                Msg::Updated(r) => {
                    self.busy = None;
                    self.progress = None;
                    self.update = match r {
                        Ok(exe) => UpdateState::Ready(exe),
                        Err(e) => UpdateState::Failed(e),
                    };
                }
                Msg::Fetched(r) => {
                    self.busy = None;
                    self.progress = None;
                    match r {
                        Ok(path) => self.open_path(path),
                        Err(e) => self.show_error(e),
                    }
                }
                Msg::Official(r) => {
                    self.busy = None;
                    self.progress = None;
                    match r {
                        Ok(name) => ctx.toast(Some(Icon::Check), crate::tf!("{} wurde gestartet.", name)),
                        Err(e) => self.show_error(e),
                    }
                }
            }
            ctx.request_repaint();
        }
        if self.busy.is_some() || self.winget_loading.is_some() {
            // Keep the spinner turning while work runs.
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    fn image_for(&mut self, ctx: &mut Context, key: &Path, icon: &IconImage) -> ImageId {
        if let Some(id) = self.images.get(key) {
            return *id;
        }
        let id = ctx.add_image(icon.width, icon.height, icon.rgba.clone());
        self.images.insert(key.to_path_buf(), id);
        id
    }

    fn ico_image(&mut self, ctx: &mut Context, path: &Path) -> Option<ImageId> {
        if let Some(id) = self.images.get(path) {
            return Some(*id);
        }
        let img = image::open(path).ok()?.to_rgba8();
        let icon = IconImage { width: img.width(), height: img.height(), rgba: img.into_raw() };
        Some(self.image_for(ctx, path, &icon))
    }

    fn pick_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .set_title(tr("Mac-App öffnen"))
            .add_filter(tr("Mac-Abbilder"), &["dmg", "zip", "pkg", "app", "tar", "gz", "xip"])
            .add_filter(tr("Alle Dateien"), &["*"])
            .pick_file()
        {
            self.open_path(p);
        }
    }

    fn do_install_self(&mut self, ctx: &mut Context) {
        match install::install_self() {
            Ok(path) => {
                self.dmg_assoc = install::is_dmg_associated();
                self.self_installed = true;
                ctx.toast(Some(Icon::Check), tr("Machdock ist installiert – Startmenü, „Apps“ und .dmg-Doppelklick."));
                if !install::is_running_installed() {
                    let _ = std::process::Command::new(&path).spawn();
                    ctx.host_commands.push(HostCommand::Close);
                }
            }
            Err(e) => self.show_error(format!("{e:#}")),
        }
    }

    // ---- wallpaper --------------------------------------------------------

    fn wallpaper(&mut self, ctx: &mut Context) {
        let dark = ctx.theme.dark;
        if self.wallpaper.map(|(_, d)| d) != Some(dark) {
            if let Some((old, _)) = self.wallpaper.take() {
                ctx.remove_image(old);
            }
            let (w, h) = (960u32, 640u32);
            let id = ctx.add_image(w, h, render_wallpaper(w, h, dark));
            self.wallpaper = Some((id, dark));
        }
        let Some((img, _)) = self.wallpaper else { return };
        let screen = ctx.screen.expand(64.0);
        ctx.background().image(screen, 0.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
    }
}

/// A soft, macOS-like wallpaper: a diagonal gradient with blurred colour orbs.
/// Glass needs something colourful behind it to bend.
pub(crate) fn render_wallpaper(w: u32, h: u32, dark: bool) -> Vec<u8> {
    let (top, bottom): ([f32; 3], [f32; 3]) = if dark {
        ([0.07, 0.08, 0.16], [0.03, 0.03, 0.07])
    } else {
        ([0.86, 0.90, 0.99], [0.97, 0.93, 0.96])
    };
    // (x, y, radius, colour, strength) in relative units.
    let orbs: [(f32, f32, f32, [f32; 3], f32); 4] = if dark {
        [
            (0.18, 0.22, 0.42, [0.20, 0.36, 0.95], 0.85),
            (0.82, 0.18, 0.38, [0.62, 0.26, 0.86], 0.75),
            (0.70, 0.88, 0.45, [0.10, 0.62, 0.78], 0.60),
            (0.25, 0.92, 0.30, [0.95, 0.42, 0.30], 0.45),
        ]
    } else {
        [
            (0.15, 0.20, 0.45, [0.42, 0.62, 1.00], 0.80),
            (0.85, 0.15, 0.40, [0.86, 0.60, 1.00], 0.70),
            (0.72, 0.90, 0.48, [0.40, 0.86, 0.90], 0.65),
            (0.22, 0.90, 0.32, [1.00, 0.72, 0.55], 0.55),
        ]
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let aspect = w as f32 / h as f32;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let t = (u * 0.35 + v * 0.65).clamp(0.0, 1.0);
            let mut c = [
                top[0] + (bottom[0] - top[0]) * t,
                top[1] + (bottom[1] - top[1]) * t,
                top[2] + (bottom[2] - top[2]) * t,
            ];
            for (ox, oy, r, col, s) in orbs {
                let dx = (u - ox) * aspect;
                let dy = v - oy;
                let d2 = (dx * dx + dy * dy) / (r * r);
                let k = (-d2 * 2.2).exp() * s;
                for i in 0..3 {
                    c[i] = c[i] * (1.0 - k) + col[i] * k;
                }
            }
            // Tiny dither against banding.
            let n = (((x * 7919 + y * 104_729) % 97) as f32 / 97.0 - 0.5) / 255.0;
            out.extend_from_slice(&[
                ((c[0] + n).clamp(0.0, 1.0) * 255.0) as u8,
                ((c[1] + n).clamp(0.0, 1.0) * 255.0) as u8,
                ((c[2] + n).clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Small widgets
// ---------------------------------------------------------------------------

/// Close / minimize / zoom buttons (top-left corner, like macOS) at (`x0`, `y`).
pub(crate) fn traffic_lights(ctx: &mut Context, x0: f32, y: f32) {
    const D: f32 = 13.0;
    const GAP: f32 = 8.0;
    let layer = ctx.layer(Id::new("traffic-lights"), Order::Window);
    let clip = ctx.screen;
    let colors = [Color::hex(0xFF5F57), Color::hex(0xFEBC2E), Color::hex(0x28C840)];
    let mut rects = [Rect::default(); 3];
    let mut hovered = false;
    let mut clicked = None;
    for i in 0..3 {
        let r = rect(x0 + i as f32 * (D + GAP), y, D, D);
        rects[i] = r;
        let resp = ctx.interact(Id::new(("traffic-light", i)), r.expand(3.0), clip, layer, Sense::Click);
        hovered |= resp.hovered;
        if resp.clicked { clicked = Some(i); }
    }
    let mut p = ctx.painter(layer, clip);
    for i in 0..3 {
        let r = rects[i];
        p.fill(r, D / 2.0, colors[i]);
        p.stroke(r, D / 2.0, 0.6, Color::black(0.18));
        if hovered {
            let c = r.center();
            let ink = Color::black(0.55);
            let a = 3.2;
            match i {
                0 => {
                    p.line(vec2(c.x - a, c.y - a), vec2(c.x + a, c.y + a), 1.3, ink);
                    p.line(vec2(c.x - a, c.y + a), vec2(c.x + a, c.y - a), 1.3, ink);
                }
                1 => p.line(vec2(c.x - a - 0.6, c.y), vec2(c.x + a + 0.6, c.y), 1.4, ink),
                _ => {
                    p.line(vec2(c.x - a, c.y), vec2(c.x + a, c.y), 1.3, ink);
                    p.line(vec2(c.x, c.y - a), vec2(c.x, c.y + a), 1.3, ink);
                }
            }
        }
    }
    match clicked {
        Some(0) => crate::chrome::close(),
        Some(1) => crate::chrome::minimize(),
        Some(2) => crate::chrome::toggle_maximize(),
        _ => {}
    }
}


// ---------------------------------------------------------------------------
// More small widgets
// ---------------------------------------------------------------------------

fn badge(ui: &mut Ui, text: &str, color: Color) {
    let layout = ui.layout_text(text, &TextStyle::new(12.5).weight(Weight::Semibold));
    let r = ui.allocate(layout.size + vec2(20.0, 10.0));
    let mut p = ui.painter();
    p.fill(r, Corner::Capsule, color.alpha(0.18));
    p.text_centered(r, &layout, color, 1.0);
}

fn colored(ui: &mut Ui, text: &str, color: Color) {
    let size = ui.ctx.theme.body_size;
    ui.styled_text(text, TextStyle::new(size), color);
}

fn kv(ui: &mut Ui, k: &str, v: &str) {
    ui.horizontal(|ui| {
        ui.vertical(170.0, |ui| {
            ui.secondary(k);
        });
        ui.label(v);
    });
}

fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        crate::tf!("{} GB", format!("{:.1}", b / 1e9))
    } else if b >= 1e6 {
        crate::tf!("{} MB", format!("{:.0}", b / 1e6))
    } else {
        crate::tf!("{} KB", format!("{:.0}", b / 1e3))
    }
}

fn open_in_explorer(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// A native app built only for Apple's own chips. The runtime runs those with its ARM64 emulator.
fn arm_only(app: &AppInfo) -> bool {
    matches!(app.kind, AppKind::Native) && !app.archs.is_empty() && !app.archs.iter().any(|a| matches!(a, Arch::X86_64 | Arch::I386))
}

fn explain(app: &AppInfo) -> String {
    if arm_only(app) {
        return tr("Diese App gibt es nur für Apple-Chips (arm64), eine Intel-Fassung ist nicht enthalten. Machdock installiert sie und führt sie mit dem eingebauten ARM64-Emulator der Machdock-Runtime aus. Das ist langsamer als bei Intel-Apps, und bei großen Apps fehlt noch manches – beim Start sagt Machdock genau, was.").into();
    }
    match &app.kind {
        AppKind::Electron { has_native_modules: false, version, .. } => crate::tf!(
            "Diese App basiert auf Electron{}. Machdock lädt die passende offizielle Windows-Runtime von GitHub (Prüfsumme wird kontrolliert) und verpackt den App-Code neu – danach läuft sie wie ein normales Windows-Programm.",
            version.as_ref().map(|v| format!(" {v}")).unwrap_or_default()
        ),
        AppKind::Electron { .. } => tr("Electron-App mit nativen macOS-Modulen. Die Oberfläche läuft meist, einzelne Funktionen können fehlen. Gibt es eine offizielle Windows-Version, ist die die bessere Wahl.").into(),
        AppKind::Java { .. } => tr("Java-App: Der Programmcode ist plattformunabhängig und läuft mit einer Java-Runtime unter Windows. Machdock legt dafür eine Verknüpfung an.").into(),
        AppKind::WineWrapped { .. } => tr("Dieses Paket ist eigentlich ein Windows-Programm, das auf dem Mac mit Wine lief. Machdock holt die enthaltene Windows-EXE heraus und installiert sie direkt.").into(),
        AppKind::Unity => tr("Unity-Spiel: Die Engine ist macOS-spezifisch. Hol dir die Windows-Version (z. B. bei Steam, itch.io oder beim Entwickler).").into(),
        AppKind::PyBrain { .. } => tr("Die Oberfläche dieser App ist macOS-Code, ihre eigentliche Logik aber ein Python-Programm. Machdock installiert dafür Python von python.org und die nötigen Pakete von PyPI (Prüfsummen werden kontrolliert) und zeigt die App in einem eigenen Machdock-Fenster.").into(),
        AppKind::CoreApp { .. } if crate::coreapp::has_own_window(app) => tr("Python-App mit plattformübergreifender Oberfläche: Machdock installiert Python für Windows von python.org und die nötigen Pakete von PyPI (Prüfsummen werden kontrolliert). Die App öffnet danach ihr Original-Fenster.").into(),
        AppKind::CoreApp { lang } => crate::tf!("Die Oberfläche dieser App ist macOS-Code, ihre eigentliche Logik aber ein {}-Programm. Machdock installiert den Kern für Windows und startet ihn in einem eigenen Machdock-Fenster.", lang.label()),
        AppKind::Python => tr("Python-App (py2app): Enthält macOS-spezifische Bibliotheken und läuft daher nicht direkt. Viele Python-Tools gibt es auch für Windows.").into(),
        AppKind::Native => tr("Native macOS-App: Machdock installiert sie und startet sie mit der eigenen Machdock-Runtime. Viele Apps mit AppKit- oder SwiftUI-Oberfläche laufen schon, bei anderen fehlt noch etwas – beim Start sagt Machdock genau, was. Am besten läuft die Windows-Version, viele Apps gibt es für beide Systeme.").into(),
    }
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

impl App for MachdockApp {
    fn setup(&mut self, ctx: &mut Context) {
        self.waker = ctx.waker();
        // tests and screenshots: start on a given page
        if let Some(p) = std::env::var("MACHDOCK_PAGE").ok().and_then(|p| p.parse::<usize>().ok()).filter(|p| *p <= PAGE_SETTINGS) {
            self.page = p;
        }
        ctx.theme.accent = Color::BLUE;
        self.airdrop_setup();
        update::clean_up();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if self.settings.auto_update && now.saturating_sub(self.settings.update_checked) >= 24 * 3600 && std::env::var_os("MACHDOCK_PAGE").is_none() && !HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
            self.start_update_check();
        }
        if let Some(p) = self.pending_open.take() {
            self.open_path(p);
        }
    }

    fn window_created(&mut self, window: &winit::window::Window) {
        crate::chrome::install(window);
    }

    fn file_dropped(&mut self, ctx: &mut Context, path: &Path) {
        if self.page == PAGE_AIRDROP {
            self.airdrop_dropped(path);
        } else {
            self.open_path(path.to_path_buf());
        }
        ctx.request_repaint();
    }

    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        ctx.theme.dark = self.dark();
        ctx.theme.glass_tint = self.settings.glass_tint;
        ctx.theme.reduce_transparency = self.settings.reduce_transparency;
        self.poll(ctx);
        self.airdrop_poll(ctx);
        self.wallpaper(ctx);

        let screen = ctx.screen;
        let side = rect(MARGIN, MARGIN, SIDEBAR_W, screen.height() - 2.0 * MARGIN);
        let page = Rect { min: vec2(side.max.x + MARGIN, 0.0), max: screen.max };

        region(ctx, ("page", self.page), page, |ui| {
            ScrollArea::new().id("page").insets(26.0, 26.0).content_width(860.0).show(ui, |ui| {
                ui.padded(vec2(24.0, 0.0), |ui| match self.page {
                    PAGE_LIBRARY => self.page_library(ui),
                    PAGE_DISCOVER => self.page_discover(ui),
                    PAGE_AIRDROP => self.page_airdrop(ui),
                    PAGE_SETTINGS => self.page_settings(ui),
                    _ => self.page_open(ui),
                });
            });
        });

        Panel::new("sidebar", side).padding(16.0).show(ctx, |ui| self.sidebar(ui));

        traffic_lights(ctx, side.min.x + 18.0, side.min.y + 18.0);
        self.overlays(ctx);
    }
}

impl MachdockApp {
    fn sidebar(&mut self, ui: &mut Ui) {
        let tc = ui.surface.text_color();
        ui.space(26.0);
        ui.styled_text("Machdock", TextStyle::new(22.0).weight(Weight::Bold), tc);
        ui.caption(tr("Mac-Apps unter Windows"));
        ui.space(14.0);
        let lib = if self.installed.is_empty() {
            tr("Bibliothek").to_string()
        } else {
            crate::tf!("Bibliothek  ·  {}", self.installed.len())
        };
        let before = self.page;
        nav_list(
            ui,
            &mut self.page,
            &[(Icon::Download, tr("Öffnen")), (Icon::Grid, lib.as_str()), (Icon::Star, tr("Entdecken")), (Icon::Share, "AirDrop"), (Icon::Gear, tr("Einstellungen"))],
        );
        if self.page != before && self.page == PAGE_LIBRARY {
            self.installed = install::list_installed();
        }

        if let Some(status) = self.busy.clone() {
            let h = ui.available_height();
            ui.space((h - 160.0).max(0.0));
            ui.card(|ui| {
                ui.add(Spinner::new().size(18.0));
                ui.caption(&status);
                if let Some(f) = self.progress {
                    ui.add(ProgressBar::new(f).height(5.0));
                }
            });
        }
    }

    // ---- Open page --------------------------------------------------------

    fn page_open(&mut self, ui: &mut Ui) {
        if self.opened.is_none() && self.busy.is_some() {
            ui.space(150.0);
            ui.with_max_width(440.0, |ui| {
                ui.card(|ui| {
                    ui.align = Align::Center;
                    ui.add(Spinner::new().size(36.0));
                    ui.subheading(&self.busy.clone().unwrap_or_default());
                    match self.progress {
                        Some(f) => {
                            ui.add(ProgressBar::new(f).height(6.0));
                            ui.caption(&crate::tf!("{} %", format!("{:.0}", f * 100.0)));
                        }
                        None => {
                            ui.caption(tr("Das kann bei großen Abbildern einen Moment dauern."));
                        }
                    }
                });
            });
            return;
        }

        if self.opened.is_none() {
            ui.heading(tr("Mac-App öffnen"));
            ui.secondary(tr("Zieh eine .dmg-, .zip- oder .pkg-Datei ins Fenster. Machdock zeigt dir, was drin ist und ob es unter Windows laufen kann."));
            ui.space(8.0);

            if !self.self_installed {
                ui.card(|ui| {
                    ui.horizontal(|ui| {
                        let r = ui.allocate(vec2(28.0, 28.0));
                        let accent = ui.ctx.theme.accent;
                        ui.painter().icon(r.center(), 22.0, Icon::Info, accent);
                        ui.vertical(420.0, |ui| {
                            ui.strong(tr("Machdock ist noch nicht installiert"));
                            ui.caption(tr("Dann erscheint es im Startmenü und öffnet DMGs per Doppelklick."));
                        });
                        ui.horizontal_right(|ui| {
                            if ui.add(Button::new(tr("Machdock installieren")).icon(Icon::Download).prominent()).clicked() {
                                self.do_install_self(ui.ctx);
                            }
                        });
                    });
                });
            }

            // Drop zone.
            ui.card(|ui| {
                ui.align = Align::Center;
                ui.space(26.0);
                let r = ui.allocate(vec2(64.0, 64.0));
                let col = ui.surface.secondary_color();
                ui.painter().icon(r.center(), 54.0, Icon::Download, col);
                let tc = ui.surface.text_color();
                ui.styled_text(tr("DMG hierher ziehen"), TextStyle::new(21.0).weight(Weight::Semibold), tc);
                ui.secondary(tr("oder"));
                if ui.add(Button::new(tr("Datei auswählen …")).icon(Icon::Folder).prominent().large()).clicked() {
                    self.pick_file();
                }
                ui.space(4.0);
                ui.caption(tr("DMGs mit HFS+ und APFS liest Machdock selbst – ohne Zusatzprogramme."));
                ui.space(20.0);
            });

            section(ui, tr("Was Machdock kann"), |ui| {
                let rows = [
                    (GREEN, tr("Electron-Apps"), tr("werden mit der offiziellen Windows-Runtime neu verpackt und installiert.")),
                    (GREEN, tr("Java-Apps"), tr("laufen mit einer installierten Java-Runtime (z. B. OpenJDK).")),
                    (GREEN, tr("Wine-Pakete"), tr("enthalten eine echte Windows-EXE – die wird direkt installiert.")),
                    (ORANGE, tr("Native Mac-Apps"), tr("(Swift, SwiftUI, Cocoa; Intel und Apple-Chips) laufen in der Machdock-Runtime, einfachere gut, grosse nur teilweise.")),
                    (RED, tr("Was nicht geht"), tr("Spiele mit Metal, Chromium-Browser und sehr grosse Programme. Dafür sucht Machdock die Windows-Version.")),
                ];
                for (c, t, d) in rows {
                    ui.horizontal(|ui| {
                        ui.vertical(190.0, |ui| badge(ui, t, c));
                        // in its own column, so that a long line wraps instead of running out of the card
                        let w = ui.available_width();
                        ui.vertical(w, |ui| ui.secondary(d));
                    });
                }
            });
            return;
        }

        let opened = self.opened.clone().unwrap();
        let src_name = opened.source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut close = false;
        let mut pick = false;
        ui.horizontal(|ui| {
            ui.heading(&src_name);
            ui.horizontal_right(|ui| {
                pick = ui.add(Button::new(tr("Andere Datei")).icon(Icon::Folder)).clicked();
                close = ui.add(Button::new(tr("Schließen")).icon(Icon::Close)).clicked();
            });
        });
        if close {
            self.opened = None;
            ui.ctx.request_relayout();
            return;
        }
        if pick {
            self.pick_file();
        }
        for note in &opened.notes {
            ui.caption(note);
        }

        if opened.apps.is_empty() {
            section(ui, tr("Keine App gefunden"), |ui| {
                ui.label(tr("In diesem Abbild wurde kein .app-Bundle gefunden. Du kannst dir den Inhalt trotzdem ansehen."));
                if ui.add(Button::new(tr("Inhalt im Explorer öffnen")).icon(Icon::Folder)).clicked() {
                    open_in_explorer(&opened.extract_dir);
                }
            });
            return;
        }

        if opened.apps.len() > 1 {
            ui.horizontal(|ui| {
                for (i, app) in opened.apps.iter().enumerate() {
                    if ui.add(Button::new(&app.name).selected(i == self.selected)).clicked() {
                        self.selected = i;
                        self.show_plist = false;
                    }
                }
            });
        }

        let idx = self.selected.min(opened.apps.len() - 1);
        let app = opened.apps[idx].clone();
        self.app_card(ui, &app, &opened);
    }

    fn app_card(&mut self, ui: &mut Ui, app: &AppInfo, opened: &OpenedImage) {
        let img = app.icon.as_ref().map(|ic| self.image_for(ui.ctx, &app.bundle_path, ic));
        let support = app.kind.support();

        ui.card(|ui| {
            ui.horizontal(|ui| {
                match img {
                    Some(id) => {
                        ui.image(id, vec2(112.0, 112.0), 24.0);
                    }
                    None => {
                        let r = ui.allocate(vec2(112.0, 112.0));
                        let fill = ui.surface.strong_fill_color();
                        let fg = ui.surface.secondary_color();
                        let mut p = ui.painter();
                        p.fill(r, Corner::Radius(24.0), fill);
                        p.icon(r.center(), 46.0, Icon::Window, fg);
                    }
                }
                ui.space(10.0);
                ui.vertical(560.0, |ui| {
                    let tc = ui.surface.text_color();
                    ui.styled_text(&app.name, TextStyle::new(28.0).weight(Weight::Bold), tc);
                    let mut sub = Vec::new();
                    if let Some(v) = &app.version {
                        sub.push(crate::tf!("Version {}", v));
                    }
                    if let Some(b) = &app.bundle_id {
                        sub.push(b.clone());
                    }
                    ui.secondary(&sub.join("  ·  "));
                    ui.horizontal(|ui| {
                        let (txt, col) = match support {
                            Support::Installable => (tr("Installierbar"), GREEN),
                            Support::Experimental => (tr("Experimentell"), ORANGE),
                            Support::Runtime if arm_only(app) => (tr("Machdock-Runtime mit ARM64-Emulator (experimentell)"), ORANGE),
                            Support::Runtime => (tr("Machdock-Runtime (experimentell)"), ORANGE),
                            Support::Unsupported => (tr("Läuft nicht unter Windows"), RED),
                        };
                        badge(ui, txt, col);
                        let accent = ui.ctx.theme.accent;
                        badge(ui, app.kind.label(), accent);
                        for a in &app.archs {
                            badge(ui, &a.label(), Color::gray(0.55));
                        }
                    });
                });
            });

            ui.space(4.0);
            ui.secondary(&explain(app));

            let needs_version = matches!(&app.kind, AppKind::Electron { version: None, .. });
            if needs_version {
                ui.horizontal(|ui| {
                    colored(ui, tr("Electron-Version nicht erkannt:"), ORANGE);
                    ui.add(TextEdit::new(&mut self.electron_override).hint(tr("z. B. 33.2.1")).width(140.0));
                });
            }
            let override_ok = {
                let v = self.electron_override.trim();
                v.split('.').count() == 3 && v.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            };

            ui.space(4.0);
            let busy = self.busy.is_some();
            ui.horizontal(|ui| {
                if support != Support::Unsupported {
                    let label = match support {
                        Support::Experimental if !matches!(app.kind, AppKind::CoreApp { .. }) => tr("Trotzdem installieren"),
                        Support::Runtime => tr("Mit Machdock-Runtime installieren"),
                        _ => tr("Installieren"),
                    };
                    let enabled = !busy && (!needs_version || override_ok);
                    let clicked = ui.add_enabled(enabled, |ui| {
                        let b = Button::new(label).icon(Icon::Download);
                        ui.add(if support == Support::Runtime { b } else { b.prominent() }).clicked()
                    });
                    if clicked {
                        let mut a = app.clone();
                        if let AppKind::Electron { version, .. } = &mut a.kind {
                            if version.is_none() {
                                *version = Some(self.electron_override.trim().to_string());
                            }
                        }
                        self.start_install(a);
                    }
                }
                if self.winget_ok {
                    let mut b = Button::new(tr("Windows-Version suchen")).icon(Icon::Search);
                    if matches!(support, Support::Unsupported | Support::Runtime) {
                        b = b.prominent();
                    }
                    if ui.add(b).clicked() {
                        self.start_winget(app.name.clone());
                        self.start_oss(app);
                    }
                }
                if ui.add(Button::new(tr("Im Web suchen")).icon(Icon::Link)).clicked() {
                    ui.ctx.host_commands.push(HostCommand::OpenUrl(winget::web_search_url(&app.name)));
                }
            });
            ui.horizontal(|ui| {
                if ui.add(Button::new(tr("Inhalt")).icon(Icon::Folder)).clicked() {
                    open_in_explorer(&app.bundle_path);
                }
                if ui.add(Button::new("Info.plist").icon(Icon::Layers).selected(self.show_plist)).clicked() {
                    self.show_plist = !self.show_plist;
                }
            });
        });

        self.official_version(ui, app);

        // What the bundle consists of and which parts run on Windows.
        if !app.runtimes.is_empty() {
            let d = coreapp::describe(app);
            section(ui, tr("Was Machdock gefunden hat"), |ui| {
                for (title, items, color) in [(tr("Gefunden"), &d.found, Color::BLUE), (tr("Läuft unter Windows"), &d.runs, GREEN), (tr("Läuft nicht"), &d.not_runs, ORANGE)] {
                    if !items.is_empty() {
                        colored(ui, title, color);
                        for i in items {
                            ui.secondary(&format!("•  {i}"));
                        }
                    }
                }
            });
        }

        // winget results.
        let loading = self.winget_loading.as_deref() == Some(app.name.as_str());
        if loading || self.winget_results.contains_key(&app.name) {
            let results = self.winget_results.get(&app.name).cloned();
            section(ui, tr("Windows-Versionen (winget)"), |ui| {
                if loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.secondary(tr("Suche …"));
                    });
                    return;
                }
                match results {
                    Some(Ok(list)) if list.is_empty() => {
                        ui.secondary(tr("Keine passende Windows-Version in winget gefunden. Versuch „Im Web suchen“."));
                    }
                    Some(Ok(list)) => {
                        for p in list {
                            ui.horizontal(|ui| {
                                ui.vertical(460.0, |ui| {
                                    ui.strong(&p.name);
                                    ui.caption(&format!("{}  ·  {}", p.id, p.version));
                                });
                                ui.horizontal_right(|ui| {
                                    if ui.add(Button::new(tr("Installieren")).icon(Icon::Download)).clicked() {
                                        match winget::install_interactive(&p.id) {
                                            Ok(()) => ui.ctx.toast(Some(Icon::Download), crate::tf!("winget installiert {} in einem eigenen Fenster.", p.name)),
                                            Err(e) => ui.ctx.toast(Some(Icon::Warning), format!("{e:#}")),
                                        }
                                    }
                                });
                            });
                            ui.separator();
                        }
                    }
                    Some(Err(e)) => colored(ui, &e, RED),
                    None => {}
                }
            });
        }

        section(ui, tr("Details"), |ui| {
            kv(ui, tr("Typ"), app.kind.label());
            kv(ui, tr("Größe"), &human_size(app.size_bytes));
            if let Some(m) = &app.min_macos {
                kv(ui, tr("Benötigt macOS"), &crate::tf!("{} oder neuer", m));
            }
            if !app.archs.is_empty() {
                kv(ui, tr("Architektur"), &app.archs.iter().map(|a| a.label()).collect::<Vec<_>>().join(tr(", ")));
            }
            match &app.kind {
                AppKind::Electron { version, .. } => kv(ui, "Electron", version.as_deref().unwrap_or(tr("unbekannt"))),
                AppKind::Java { main_class: Some(c), .. } => kv(ui, tr("Main-Klasse"), c),
                AppKind::WineWrapped { exes } => {
                    if let Some(e) = exes.first() {
                        kv(ui, tr("Windows-EXE"), &e.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    }
                }
                _ => {}
            }
            if let Some(c) = &app.copyright {
                kv(ui, tr("Copyright"), c);
            }
            kv(ui, tr("Entpackt nach"), &opened.extract_dir.display().to_string());
        });

        if self.show_plist {
            let text = app.info_plist_text.clone();
            section(ui, "Info.plist", |ui| {
                ScrollArea::both().id("plist").height(360.0).content_width(1200.0).show(ui, |ui| {
                    let col = ui.surface.text_color();
                    ui.styled_text(&text, TextStyle::new(12.0).mono(), col);
                });
            });
        }
    }

    /// "Offizielle Windows-Version gefunden" (GitHub release of the app's own repository).
    fn official_version(&mut self, ui: &mut Ui, app: &AppInfo) {
        let Some(repo) = oss::find_repo(app) else { return };
        let Some(state) = self.oss_results.get(&repo).cloned() else { return };
        let busy = self.busy.is_some();
        section(ui, tr("Windows-Version auf GitHub"), |ui| match state {
            None => ui.horizontal(|ui| {
                ui.spinner();
                ui.secondary(&crate::tf!("Suche auf GitHub ({}) …", repo));
            }),
            Some(Err(e)) => colored(ui, &e, RED),
            Some(Ok(None)) => {
                ui.secondary(&crate::tf!("Das Projekt {} bietet auf GitHub keine Windows-Version an.", repo));
            }
            Some(Ok(Some(a))) => {
                ui.strong(&crate::tf!("Windows-Version gefunden: {} ({})", a.name, human_size(a.size)));
                ui.caption(&crate::tf!("Von github.com/{}  ·  {}. Machdock kennt das Projekt nur aus den Angaben in der App. Prüfe, ob es das richtige ist, bevor du installierst.", a.repo, a.tag));
                ui.horizontal(|ui| {
                    if a.is_installer() && ui.add_enabled(!busy, |ui| ui.add(Button::new(tr("Herunterladen und installieren")).icon(Icon::Download).prominent()).clicked()) {
                        self.start_official(a.clone());
                    }
                    if ui.add(Button::new(tr("Release-Seite öffnen")).icon(Icon::Link)).clicked() {
                        ui.ctx.host_commands.push(HostCommand::OpenUrl(a.page.clone()));
                    }
                });
            }
        });
    }

    // ---- Library ----------------------------------------------------------

    fn page_library(&mut self, ui: &mut Ui) {
        ui.heading(tr("Bibliothek"));
        ui.secondary(tr("Mit Machdock installierte Apps. Sie stehen auch im Startmenü unter „Machdock“ und in den Windows-Einstellungen unter „Apps“."));
        ui.space(6.0);

        if self.installed.is_empty() {
            ui.card(|ui| {
                ui.align = Align::Center;
                ui.space(12.0);
                let r = ui.allocate(vec2(48.0, 48.0));
                let col = ui.surface.secondary_color();
                ui.painter().icon(r.center(), 40.0, Icon::Grid, col);
                ui.subheading(tr("Noch keine Apps installiert"));
                ui.secondary(tr("Öffne eine DMG, um loszulegen."));
                if ui.add(Button::new(tr("DMG öffnen")).icon(Icon::Download).prominent()).clicked() {
                    self.page = PAGE_OPEN;
                    ui.ctx.request_relayout();
                }
                ui.space(12.0);
            });
            return;
        }

        let apps = self.installed.clone();
        for app in apps {
            let img = app.icon_ico.as_ref().and_then(|p| self.ico_image(ui.ctx, p));
            ui.card(|ui| {
                ui.horizontal(|ui| {
                    match img {
                        Some(id) => {
                            ui.image(id, vec2(48.0, 48.0), 11.0);
                        }
                        None => {
                            let r = ui.allocate(vec2(48.0, 48.0));
                            let c = ui.surface.secondary_color();
                            ui.painter().icon(r.center(), 32.0, Icon::Window, c);
                        }
                    }
                    ui.vertical(360.0, |ui| {
                        ui.strong(&app.name);
                        let mut sub = vec![app.kind.clone()];
                        if let Some(v) = &app.version {
                            sub.insert(0, crate::tf!("Version {}", v));
                        }
                        ui.caption(&sub.join("  ·  "));
                    });
                    ui.horizontal_right(|ui| {
                        if ui.add(Button::new(tr("Entfernen")).icon(Icon::Trash).tinted(RED)).clicked() {
                            self.confirm_uninstall = Some(app.id.clone());
                            self.confirm_open = true;
                        }
                        if ui.icon_button(Icon::Folder).on_hover_text(ui, tr("Ordner öffnen")).clicked() {
                            open_in_explorer(&app.install_dir);
                        }
                        if ui.add(Button::new(tr("Starten")).icon(Icon::Play).prominent()).clicked() {
                            if let Err(e) = install::launch(&app) {
                                ui.ctx.toast(Some(Icon::Warning), format!("{e:#}"));
                            }
                        }
                    });
                });
            });
        }
    }

    // ---- Settings ---------------------------------------------------------

    fn page_settings(&mut self, ui: &mut Ui) {
        ui.heading(tr("Einstellungen"));
        ui.space(6.0);
        let before = self.settings.clone();

        section(ui, tr("Machdock auf diesem PC"), |ui| {
            let title = if self.self_installed { tr("Installiert") } else { tr("Nicht installiert (portable Version)") };
            SettingsRow::new(title).icon(Icon::Window, if self.self_installed { GREEN } else { ORANGE }).show(ui, |ui| {
                if !self.self_installed {
                    if ui.add(Button::new(tr("Installieren")).icon(Icon::Download).prominent()).clicked() {
                        self.do_install_self(ui.ctx);
                    }
                } else if ui.add(Button::new(tr("Deinstallieren …")).icon(Icon::Trash).tinted(RED)).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--uninstall-self").spawn();
                        ui.ctx.host_commands.push(HostCommand::Close);
                    }
                }
            });
            if self.self_installed {
                ui.caption(&install::self_install_dir().display().to_string());
            }
            let apps_dir = self.apps_dir.clone();
            SettingsRow::new(tr("Installierte Mac-Apps")).icon(Icon::Folder, Color::BLUE).show(ui, |ui| {
                if ui.add(Button::new(tr("Ordner öffnen")).icon(Icon::Folder)).clicked() {
                    open_in_explorer(&apps_dir);
                }
            });
            ui.caption(&shown_path(&apps_dir));
        });

        section(ui, tr("Updates"), |ui| {
            let (mut check, mut get, mut restart) = (false, None, None);
            SettingsRow::new(&format!("Machdock {}", env!("CARGO_PKG_VERSION"))).icon(Icon::Download, GREEN).show(ui, |ui| match &self.update {
                UpdateState::Checking => {
                    ui.add(Spinner::new().size(16.0));
                }
                UpdateState::Installing => badge(ui, tr("Lädt …"), ORANGE),
                UpdateState::Found(u) => {
                    if ui.add(Button::new(&crate::tf!("Version {} installieren", u.version)).icon(Icon::Download).prominent()).clicked() {
                        get = Some(u.clone());
                    }
                }
                UpdateState::Ready(exe) => {
                    if ui.add(Button::new(tr("Neu starten")).prominent()).clicked() {
                        restart = Some(exe.clone());
                    }
                }
                _ => {
                    if ui.add(Button::new(tr("Jetzt suchen"))).clicked() {
                        check = true;
                    }
                }
            });
            match &self.update {
                UpdateState::UpToDate => {
                    ui.caption(tr("Machdock ist aktuell."));
                }
                UpdateState::Found(u) => {
                    ui.caption(&crate::tf!("Neu: {} ({}). Machdock prüft die Datei vor dem Einsetzen gegen die Prüfsumme von GitHub.", u.page, human_size(u.size)));
                }
                UpdateState::Ready(_) => {
                    ui.caption(tr("Die neue Version ist eingesetzt und läuft nach dem Neustart."));
                }
                UpdateState::Failed(e) => {
                    ui.caption(&crate::tf!("Update fehlgeschlagen: {}", e));
                }
                _ => {}
            }
            SettingsRow::new(tr("Einmal am Tag nach Updates suchen")).icon(Icon::Search, Color::TEAL).show(ui, |ui| {
                ui.add(Toggle::new(&mut self.settings.auto_update));
            });
            ui.caption(&crate::tf!("Machdock fragt dafür nur die öffentliche Seite github.com/{} ab und sendet nichts über dich oder diesen PC.", update::REPO));
            if check {
                self.start_update_check();
            } else if let Some(u) = get {
                self.start_update(u);
            } else if let Some(exe) = restart {
                let _ = std::process::Command::new(exe).spawn();
                ui.ctx.host_commands.push(HostCommand::Close);
            }
        });

        section(ui, tr("Dock und Launchpad"), |ui| {
            let was = dock_page::running();
            let mut on = was;
            SettingsRow::new(tr("Dock anzeigen")).icon(Icon::Grid, Color::BLUE).show(ui, |ui| {
                ui.add(Toggle::new(&mut on));
            });
            if on != was {
                dock_page::set_running(on);
                ui.ctx.request_repaint_after(std::time::Duration::from_millis(1500));
            }
            let auto = dock_page::autostart();
            let mut a = auto;
            SettingsRow::new(tr("Dock mit Windows starten")).icon(Icon::Window, Color::INDIGO).show(ui, |ui| {
                ui.add(Toggle::new(&mut a));
            });
            if a != auto {
                dock_page::set_autostart(a);
            }
            ui.caption(tr("Das Dock zeigt deine installierten Mac-Apps unten am Bildschirm. Sein erstes Symbol öffnet das Launchpad mit allen Apps und einer Suche."));
        });

        section(ui, tr("Sprache"), |ui| {
            let names: Vec<&str> = std::iter::once(crate::i18n::tr("System")).chain(crate::i18n::LANGS.iter().map(|l| l.1)).collect();
            let was = if self.settings.language.is_empty() { 0 } else { crate::i18n::index_of(&self.settings.language) + 1 };
            let mut idx = was;
            ui.add(Segmented::new(&mut idx, &names).width(ui.available_width().min(720.0)));
            if idx != was {
                self.settings.language = if idx == 0 { String::new() } else { crate::i18n::LANGS[idx - 1].0.to_string() };
                crate::i18n::set(&self.settings.language);
                save_settings(&self.settings);
            }
        });

        section(ui, tr("Darstellung"), |ui| {
            let mut idx = match self.settings.appearance {
                Appearance::System => 0,
                Appearance::Light => 1,
                Appearance::Dark => 2,
            };
            // The segmented control gets its own full-width line: inside a SettingsRow's trailing slot it
            // is clamped to last frame's width and never grows (labels overlapped).
            SettingsRow::new(tr("Erscheinungsbild")).icon(Icon::Moon, Color::INDIGO).show(ui, |_| {});
            ui.add(Segmented::new(&mut idx, &[tr("System"), tr("Hell"), tr("Dunkel")]).width(ui.available_width().min(420.0)));
            ui.space(6.0);
            self.settings.appearance = match idx {
                1 => Appearance::Light,
                2 => Appearance::Dark,
                _ => Appearance::System,
            };
            SettingsRow::new(tr("Glas-Tönung")).icon(Icon::Drop, Color::TEAL).show(ui, |ui| {
                let r = ui.add(Slider::new(&mut self.settings.glass_tint, 0.0..=1.0).width(220.0));
                ui.ctx.access_label(r.id, tr("Glas-Tönung"));
            });
            SettingsRow::new(tr("Transparenz reduzieren")).icon(Icon::Eye, Color::PURPLE).show(ui, |ui| {
                ui.add(Toggle::new(&mut self.settings.reduce_transparency));
            });
        });

        section(ui, tr("Integration"), |ui| {
            let mut on = self.dmg_assoc;
            SettingsRow::new(tr("DMG-Dateien per Doppelklick öffnen")).icon(Icon::Link, Color::BLUE).show(ui, |ui| {
                ui.add(Toggle::new(&mut on));
            });
            if on != self.dmg_assoc {
                let r = if on {
                    std::env::current_exe().map_err(anyhow::Error::from).and_then(|exe| install::register_dmg_association(&exe))
                } else {
                    install::unregister_dmg_association()
                };
                if let Err(e) = r {
                    self.show_error(format!("{e:#}"));
                }
                self.dmg_assoc = install::is_dmg_associated();
            }
        });

        section(ui, tr("Werkzeuge"), |ui| {
            let seven = self.seven_zip.clone();
            let wg = self.winget_ok;
            SettingsRow::new(tr("7-Zip (optional, für .pkg/.zip/.xip)")).icon(Icon::Layers, Color::ORANGE).show(ui, |ui| match &seven {
                Some(_) => badge(ui, tr("Gefunden"), GREEN),
                None => {
                    if wg && ui.add(Button::new(tr("Installieren")).icon(Icon::Download).prominent()).clicked() {
                        let _ = winget::install_interactive("7zip.7zip");
                    }
                }
            });
            SettingsRow::new(tr("winget (Windows-Versionen)")).icon(Icon::Search, Color::BLUE).show(ui, |ui| {
                if wg { badge(ui, tr("Gefunden"), GREEN) } else { badge(ui, tr("Fehlt"), ORANGE) }
            });
            let java = self.java.clone();
            SettingsRow::new(tr("Java (für Java-Apps)")).icon(Icon::Flash, Color::RED).show(ui, |ui| match &java {
                Some(_) => badge(ui, tr("Gefunden"), GREEN),
                None => {
                    if wg && ui.add(Button::new(tr("OpenJDK installieren")).icon(Icon::Download)).clicked() {
                        let _ = winget::install_interactive("Microsoft.OpenJDK.21");
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Erneut prüfen")).clicked() {
                    self.seven_zip = dmg::find_7zip();
                    self.winget_ok = winget::available();
                    self.java = install::find_java();
                }
                if ui.add(Button::new(tr("Temporäre Dateien löschen")).icon(Icon::Trash)).clicked() {
                    self.opened = None;
                    for (_, id) in self.images.drain() {
                        ui.ctx.remove_image(id);
                    }
                    dmg::cleanup_temp();
                    ui.ctx.toast(Some(Icon::Check), tr("Temporäre Dateien gelöscht."));
                }
            });
        });

        section(ui, tr("Über Machdock"), |ui| {
            ui.secondary(&crate::tf!("Version {}  ·  Oberfläche: rust-glass 0.4", env!("CARGO_PKG_VERSION")));
            ui.label(
                tr("macOS-Programme (Mach-O) laufen unter Windows nicht nativ. Machdock entpackt DMGs, erkennt plattformübergreifende Apps \
                 (Electron, Java, Wine-Pakete) und installiert sie mit Windows-Runtimes – oder hilft dir, die offizielle Windows-Version zu finden."),
            );
        });

        if before.appearance != self.settings.appearance
            || before.glass_tint != self.settings.glass_tint
            || before.reduce_transparency != self.settings.reduce_transparency
        {
            save_settings(&self.settings);
            ui.ctx.request_repaint();
        }
    }

    // ---- Overlays ---------------------------------------------------------

    fn overlays(&mut self, ctx: &mut Context) {
        self.airdrop_overlay(ctx);
        let msg = self.error.clone().unwrap_or_default();
        alert(ctx, Id::new("error"), &mut self.error_open, tr("Das hat nicht geklappt"), &msg, &[tr("OK")]);

        let id = self.confirm_uninstall.clone().unwrap_or_default();
        let name = self.installed.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or(id.clone());
        let picked = alert(
            ctx,
            Id::new("confirm_uninstall"),
            &mut self.confirm_open,
            &crate::tf!("„{}“ entfernen?", name),
            tr("Die App, ihre Verknüpfung und der Eintrag in den Windows-Einstellungen werden gelöscht."),
            &[tr("Abbrechen"), tr("Entfernen")],
        );
        if picked == Some(1) {
            match install::uninstall(&id) {
                Ok(()) => ctx.toast(Some(Icon::Trash), crate::tf!("{} wurde entfernt.", name)),
                Err(e) => self.show_error(format!("{e:#}")),
            }
            self.installed = install::list_installed();
        }
    }
}

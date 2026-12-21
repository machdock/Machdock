//! The Dock: a small window of its own (`machdock --dock`) at the bottom of the screen with the installed
//! Mac apps, as on a Mac. Its first tile opens the Launchpad, a grid of all apps with a search field.

use super::*;
use crate::i18n::tr;
use std::sync::atomic::Ordering;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TITLE: &str = "Machdock Dock";
const TILE: f32 = 62.0;
const DOCK_H: f32 = 82.0;
const PAD_SIZE: (f32, f32) = (860.0, 580.0);
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "MachdockDock";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The window of a running Dock, if there is one.
fn find() -> HWND {
    // SAFETY: a null-terminated title; the class is not given.
    unsafe { FindWindowW(std::ptr::null(), wide(TITLE).as_ptr()) }
}

pub fn running() -> bool {
    !find().is_null()
}

/// Shows the Dock (a process of its own) or closes it.
pub fn set_running(on: bool) {
    if on == running() {
        return;
    }
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--dock").spawn();
        }
    } else {
        // SAFETY: asks that window to close; it is Machdock's own.
        unsafe { PostMessageW(find(), WM_CLOSE, 0, 0) };
    }
}

pub fn autostart() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN_KEY).is_ok_and(|k| k.get_value::<String, _>(RUN_NAME).is_ok())
}

/// Starts the Dock with Windows, or no longer.
pub fn set_autostart(on: bool) {
    let Ok((key, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN_KEY) else { return };
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value(RUN_NAME, &format!("\"{}\" --dock", exe.display()));
        }
    } else {
        let _ = key.delete_value(RUN_NAME);
    }
}

/// Width of the Dock in points for `n` apps (plus the Launchpad and the Machdock tile).
fn dock_width(n: usize) -> f32 {
    (n.min(14) + 2) as f32 * (TILE + 10.0) + 20.0
}

/// The apps whose name contains `query`, by name.
fn matching<'a>(apps: &'a [InstalledApp], query: &str) -> Vec<&'a InstalledApp> {
    let q = query.trim().to_lowercase();
    let mut v: Vec<&InstalledApp> = apps.iter().filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q)).collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

struct Dock {
    apps: Vec<InstalledApp>,
    loaded: Option<std::time::Instant>,
    images: HashMap<PathBuf, Option<ImageId>>,
    pad: bool,
    query: String,
    /// Size the window was last given, in points.
    placed: Option<(f32, f32)>,
    dark: bool,
    /// Machdock's own icon, for the tile that opens it.
    own: Option<ImageId>,
    back: Option<(ImageId, bool)>,
}

impl Dock {
    fn image(&mut self, ctx: &mut Context, app: &InstalledApp) -> Option<ImageId> {
        let path = app.icon_ico.as_ref()?;
        if let Some(id) = self.images.get(path) {
            return *id;
        }
        let id = image::open(path).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.add_image(i.width(), i.height(), i.into_raw())
        });
        self.images.insert(path.clone(), id);
        id
    }

    /// Puts the window at the bottom centre of the screen (Dock) or in its middle (Launchpad).
    fn place(&mut self, size: (f32, f32)) {
        if self.placed == Some(size) {
            return;
        }
        let h = crate::chrome::hwnd();
        if h.is_null() {
            return;
        }
        self.placed = Some(size);
        // SAFETY: our own window; the work area is written into `area`.
        unsafe {
            let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h);
            let s = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let mut area: RECT = std::mem::zeroed();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut RECT as *mut _, 0);
            let (aw, ah) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
            let (w, hh) = ((size.0 * s).min(aw), (size.1 * s).min(ah));
            let x = area.left as f32 + (aw - w) / 2.0;
            let y = if self.pad { area.top as f32 + (ah - hh) / 2.0 } else { area.bottom as f32 - hh - 8.0 * s };
            SetWindowPos(h, HWND_TOPMOST, x as i32, y as i32, w as i32, hh as i32, SWP_NOACTIVATE);
        }
    }

    fn tile(&mut self, ui: &mut Ui, size: f32, image: Option<ImageId>, icon: Icon) -> bool {
        let r = ui.allocate_response(vec2(size, size), Sense::Click);
        let inner = r.rect.shrink(if r.hovered() { 3.0 } else { 7.0 });
        match image {
            Some(id) => ui.painter().image(inner, inner.width() * 0.23, id, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE),
            None => {
                let c = ui.surface.secondary_color();
                ui.painter().icon(inner.center(), inner.width() * 0.7, icon, c);
            }
        }
        r.clicked()
    }

    fn open_machdock() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
}

impl App for Dock {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.accent = Color::BLUE;
        self.own = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
            let i = i.resize(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
            ctx.add_image(i.width(), i.height(), i.into_raw())
        });
        // for screenshots: start with the Launchpad open
        self.pad = std::env::var_os("MACHDOCK_DOCK_PAD").is_some();
    }

    fn window_created(&mut self, window: &winit::window::Window) {
        crate::chrome::PLAIN.store(true, Ordering::Relaxed);
        crate::chrome::install(window);
        let h = crate::chrome::hwnd();
        // SAFETY: our own window: no task bar button, above other windows.
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW as isize | WS_EX_TOPMOST as isize) & !(WS_EX_APPWINDOW as isize));
        }
    }

    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        ctx.theme.dark = self.dark;
        if self.loaded.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            self.loaded = Some(std::time::Instant::now());
            self.apps = install::list_installed();
            self.dark = load_settings().appearance != Appearance::Light;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(3));
        if self.pad && ctx.input.take_key(rust_glass::input::Key::Escape) {
            self.pad = false;
        }
        self.place(if self.pad { PAD_SIZE } else { (dock_width(self.apps.len()), DOCK_H) });

        let screen = ctx.screen;
        if self.back.map(|(_, d)| d) != Some(self.dark) {
            if let Some((old, _)) = self.back.take() {
                ctx.remove_image(old);
            }
            self.back = Some((ctx.add_image(480, 320, render_wallpaper(480, 320, self.dark)), self.dark));
        }
        if let Some((img, _)) = self.back {
            ctx.background().image(screen.expand(32.0), 0.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
        }
        let apps = self.apps.clone();
        let images: Vec<Option<ImageId>> = apps.iter().map(|a| self.image(ctx, a)).collect();
        let mut launch: Option<InstalledApp> = None;
        let (mut toggle_pad, mut open_main, mut quit) = (false, false, false);
        let pad = self.pad;
        let shown: Vec<usize> = if pad {
            let hits = matching(&apps, &self.query);
            hits.iter().filter_map(|h| apps.iter().position(|a| a.id == h.id)).collect()
        } else {
            (0..apps.len().min(14)).collect()
        };
        let mut query = std::mem::take(&mut self.query);
        Panel::new("dock", screen).padding(if pad { 22.0 } else { 10.0 }).show(ctx, |ui| {
            if !pad {
                ui.horizontal(|ui| {
                    toggle_pad = self.tile(ui, TILE, None, Icon::Grid);
                    for &i in &shown {
                        if self.tile(ui, TILE, images[i], Icon::Window) {
                            launch = Some(apps[i].clone());
                        }
                    }
                    open_main = self.tile(ui, TILE, self.own, Icon::Download);
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.heading(tr("Launchpad"));
                ui.horizontal_right(|ui| {
                    if ui.add(Button::new(tr("Schliessen")).small()).clicked() {
                        toggle_pad = true;
                    }
                    if ui.add(Button::new(tr("Dock beenden")).small()).clicked() {
                        quit = true;
                    }
                    if ui.add(Button::new(tr("Machdock öffnen")).small()).clicked() {
                        open_main = true;
                    }
                });
            });
            ui.add(TextEdit::new(&mut query).hint(tr("Apps suchen")).width(300.0));
            ui.space(8.0);
            if apps.is_empty() {
                ui.secondary(tr("Noch keine Mac-Apps installiert. Öffne in Machdock eine DMG und installiere sie; sie erscheint dann hier und im Dock."));
                return;
            }
            if shown.is_empty() {
                ui.secondary(tr("Nichts gefunden."));
                return;
            }
            ScrollArea::new().id("pad").show(ui, |ui| {
                ui.grid(6, 10.0, |ui, col| {
                    for &i in shown.iter().enumerate().filter(|(n, _)| n % 6 == col).map(|(_, i)| i) {
                        ui.align = Align::Center;
                        if self.tile(ui, 92.0, images[i], Icon::Window) {
                            launch = Some(apps[i].clone());
                        }
                        ui.caption(&apps[i].name);
                        ui.space(10.0);
                    }
                });
            });
        });
        self.query = query;
        if let Some(a) = launch {
            if let Err(e) = install::launch(&a) {
                ctx.toast(Some(Icon::Window), crate::tf!("{} ließ sich nicht starten: {}", a.name, format!("{e:#}")));
            }
            self.pad = false;
        }
        if toggle_pad {
            self.pad = !self.pad;
            self.query.clear();
        }
        if open_main {
            Self::open_machdock();
            self.pad = false;
        }
        if quit {
            ctx.host_commands.push(HostCommand::Close);
        }
        if toggle_pad || open_main {
            ctx.request_repaint();
        }
    }
}

/// Runs the Dock until it is closed.
pub fn run() -> Result<(), String> {
    // one Dock only: a second start leaves
    // SAFETY: a named mutex that lives as long as this process.
    unsafe {
        use windows_sys::Win32::Foundation::GetLastError;
        windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, wide("MachdockDock").as_ptr());
        if GetLastError() == 183 {
            return Ok(());
        }
    }
    let n = install::list_installed().len();
    let options = Options { title: TITLE.into(), size: (dock_width(n), DOCK_H), min_size: (120.0, 60.0), title_bar_follows_theme: true, ..Default::default() };
    rust_glass::run(options, Dock { apps: Vec::new(), loaded: None, images: HashMap::new(), pad: false, query: String::new(), placed: None, dark: true, own: None, back: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> InstalledApp {
        InstalledApp { id: name.to_lowercase(), name: name.into(), version: None, kind: "Mac".into(), install_dir: PathBuf::new(), launch_target: PathBuf::new(), launch_args: String::new(), shortcut: None, icon_ico: None, installed_at: String::new() }
    }

    #[test]
    fn launchpad_finds_apps_by_name() {
        let apps = [app("Stats"), app("Maccy"), app("Rectangle")];
        let names = |q: &str| matching(&apps, q).iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(""), ["Maccy", "Rectangle", "Stats"]);
        assert_eq!(names(" ac "), ["Maccy"]);
        assert_eq!(names("ST"), ["Stats"]);
        assert!(names("xyz").is_empty());
    }

    #[test]
    fn dock_grows_with_its_apps_up_to_a_limit() {
        assert!(dock_width(0) < dock_width(3));
        assert_eq!(dock_width(14), dock_width(40));
    }
}

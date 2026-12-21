//! The AirDrop page: this PC's name and state, the devices nearby, what was sent and received.

use super::*;
use crate::i18n::tr;
use crate::airdrop::{funk, funklink, AirDrop, Config, Event, Peer};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender};

struct Line {
    icon: Icon,
    color: Color,
    text: String,
    /// A received file or folder, to show in Explorer.
    path: Option<PathBuf>,
    link: Option<String>,
}

struct Request {
    from: String,
    files: Vec<String>,
    links: Vec<String>,
    answer: Sender<bool>,
    at: std::time::Instant,
}

#[derive(Default)]
pub(super) struct AirDropUi {
    service: Option<AirDrop>,
    rx: Option<Receiver<Event>>,
    peers: Vec<Peer>,
    /// Files and folders picked for sending.
    outbox: Vec<PathBuf>,
    log: Vec<Line>,
    /// Device, bytes done, bytes in all (0 = unknown), sending.
    progress: Option<(String, u64, u64, bool)>,
    asks: VecDeque<Request>,
    ask_open: bool,
    ask_shown: bool,
    name: String,
    funk: Funk,
    funk_rx: Option<Receiver<FunkMsg>>,
    funk_ask: bool,
    /// nekodrop's service is registered; when this was last looked at.
    funk_there: bool,
    funk_checked: Option<std::time::Instant>,
    /// The line to nekodrop's service, while it is installed.
    link: Option<funklink::Link>,
    /// Since when the radio link is asked for.
    link_since: Option<std::time::Instant>,
}

/// Switching the radio (nekodrop) on or off.
#[derive(Default)]
enum Funk {
    #[default]
    Idle,
    /// Its installer (`true`) or uninstaller runs.
    Working(bool),
    Failed(String),
}

enum FunkMsg {
    Done(bool, Result<(), String>),
}

fn funk_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Machdock").join("Funk")
}

/// What of a received AirDrop belongs on the clipboard: its link, or the text of a single small text file.
fn clip_text(paths: &[PathBuf], links: &[String]) -> Option<String> {
    if paths.is_empty() {
        return (links.len() == 1).then(|| links[0].clone());
    }
    let [p] = paths else { return None };
    if !links.is_empty() || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
        return None;
    }
    if std::fs::metadata(p).ok()?.len() > 256 * 1024 {
        return None;
    }
    let text = String::from_utf8(std::fs::read(p).ok()?).ok()?;
    let text = text.trim_start_matches('\u{feff}').trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

/// Where the clipboard's text waits as a file until it is sent.
fn clipboard_file() -> PathBuf {
    funk_dir().with_file_name("Zwischenablage").join("Zwischenablage.txt")
}

/// The clipboard may hold something private: its copy does not stay on the disk.
fn forget_clipboard_file() {
    let _ = std::fs::remove_file(clipboard_file());
}

/// The text on the Windows clipboard, if there is any.
fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    // SAFETY: the clipboard is opened and closed here; the block is locked while it is read and read only
    // up to its size.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13); // CF_UNICODETEXT
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(h) / 2;
                let s = std::slice::from_raw_parts(p, max);
                let len = s.iter().position(|&c| c == 0).unwrap_or(max);
                out = Some(String::from_utf16_lossy(&s[..len]));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out.filter(|t| !t.trim().is_empty())
    }
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Windows-PC".into())
}

fn inbox() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Downloads").join("AirDrop")
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

pub(super) fn open_link(url: &str) {
    // only web addresses reach this; the shell opens them in the browser
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}

impl MachdockApp {
    /// Switches AirDrop on if it was on when Machdock was last closed.
    pub(super) fn airdrop_setup(&mut self) {
        self.ad.name = self.settings.airdrop_name.clone();
        if self.settings.airdrop_on {
            self.airdrop_start();
        }
    }

    fn airdrop_start(&mut self) {
        let name = match self.ad.name.trim() {
            "" => pc_name(),
            n => n.chars().take(40).collect(),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        let wake = move || {
            if let Some(w) = &waker {
                w.wake();
            }
        };
        match AirDrop::start(Config { name, dir: inbox(), port: 8770, network: true }, tx, wake) {
            Ok(s) => {
                self.ad.service = Some(s);
                self.ad.rx = Some(rx);
            }
            Err(e) => self.show_error(crate::tf!("AirDrop konnte nicht starten: {}", e)),
        }
    }

    fn airdrop_stop(&mut self) {
        for r in self.ad.asks.drain(..) {
            let _ = r.answer.send(false);
        }
        self.ad.service = None;
        self.ad.rx = None;
        self.ad.peers.clear();
        self.ad.progress = None;
        self.ad.ask_open = false;
        self.ad.ask_shown = false;
    }

    fn airdrop_note(&mut self, icon: Icon, color: Color, text: String, path: Option<PathBuf>, link: Option<String>) {
        self.ad.log.insert(0, Line { icon, color, text, path, link });
        self.ad.log.truncate(30);
    }

    pub(super) fn airdrop_poll(&mut self, ctx: &mut Context) {
        let events: Vec<Event> = self.ad.rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for e in events {
            match e {
                Event::Peers(p) => self.ad.peers = p,
                Event::Ask { from, files, links, answer } => self.ad.asks.push_back(Request { from, files, links, answer, at: std::time::Instant::now() }),
                Event::Progress { peer, done, total, sending } => self.ad.progress = Some((peer, done, total, sending)),
                Event::Received { from, paths, links } => {
                    self.ad.progress = None;
                    if self.settings.airdrop_clipboard {
                        if let Some(text) = clip_text(&paths, &links) {
                            ctx.host_commands.push(HostCommand::Copy(text));
                            ctx.toast(Some(Icon::Copy), crate::tf!("Von {} in die Zwischenablage gelegt.", from));
                        }
                    }
                    for l in links {
                        self.airdrop_note(Icon::Link, Color::BLUE, crate::tf!("Link von {}: {}", from, l), None, Some(l));
                    }
                    if !paths.is_empty() {
                        ctx.toast(Some(Icon::Download), crate::tf!("{} von {} empfangen.", count(paths.len(), tr("Datei"), tr("Dateien")), from));
                    }
                    for p in paths {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.airdrop_note(Icon::Download, GREEN, crate::tf!("{} von {}", name, from), Some(p), None);
                    }
                }
                Event::Sent { to, count: n } => {
                    self.ad.progress = None;
                    forget_clipboard_file();
                    ctx.toast(Some(Icon::Check), crate::tf!("An {} gesendet.", to));
                    self.airdrop_note(Icon::Share, GREEN, crate::tf!("{} an {} gesendet", count(n, tr("Objekt"), tr("Objekte")), to), None, None);
                    self.ad.outbox.clear();
                }
                Event::Failed { peer, what } => {
                    self.ad.progress = None;
                    forget_clipboard_file();
                    let text = if peer.is_empty() { what } else { format!("{peer}: {what}") };
                    ctx.toast(Some(Icon::Warning), text.clone());
                    self.airdrop_note(Icon::Warning, ORANGE, text, None, None);
                }
            }
        }
    }

    /// Files dropped on the window while this page shows are queued for sending.
    pub(super) fn airdrop_dropped(&mut self, path: &Path) {
        if !self.ad.outbox.iter().any(|p| p == path) {
            self.ad.outbox.push(path.to_path_buf());
        }
    }

    /// The question whether to take what another device offers.
    /// Switches the radio on (installs the nekodrop Machdock carries) or off (removes it). Only after the
    /// user's switch; Windows asks for administrator rights.
    fn funk_switch(&mut self, on: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.ad.funk_rx = Some(rx);
        self.ad.funk = Funk::Working(on);
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let r = if on { funk::install(&funk_dir()) } else { funk::remove() };
            let _ = tx.send(FunkMsg::Done(on, r));
            if let Some(w) = &waker {
                w.wake();
            }
        });
    }

    fn funk_poll(&mut self, ctx: &mut Context) {
        let msgs: Vec<FunkMsg> = self.ad.funk_rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for m in msgs {
            let FunkMsg::Done(on, r) = m;
            self.ad.funk_there = funk::installed();
            self.ad.funk = match r {
                Err(e) => Funk::Failed(e),
                Ok(()) if on != self.ad.funk_there => Funk::Failed(if on { tr("nekodrop meldet Erfolg, sein Dienst ist aber nicht da.").into() } else { tr("nekodrop ist noch da. Vielleicht braucht Windows einen Neustart.").into() }),
                Ok(()) => Funk::Idle,
            };
            self.ad.funk_rx = None;
            self.ad.funk_checked = Some(std::time::Instant::now());
            ctx.toast(Some(Icon::Wifi), if matches!(self.ad.funk, Funk::Failed(_)) { tr("AirDrop-Funk: Das hat nicht geklappt.").to_string() } else if on { tr("AirDrop-Funk ist eingerichtet.").to_string() } else { tr("AirDrop-Funk ist entfernt, das WLAN gehört wieder Windows.").to_string() });
        }
        // look for the service now and then, only while the page is open
        if self.page == PAGE_AIRDROP && self.ad.funk_checked.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.ad.funk_checked = Some(std::time::Instant::now());
            self.ad.funk_there = funk::installed();
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
        if self.ad.funk_there && self.ad.link.is_none() && !matches!(self.ad.funk, Funk::Working(_)) {
            let waker = self.waker.clone();
            // nekodrop's own window and autostart are not needed; Machdock is the way in
            std::thread::spawn(funk::hide);
            self.ad.link = Some(funklink::Link::start(move || {
                if let Some(w) = &waker {
                    w.wake();
                }
            }));
        } else if !self.ad.funk_there || matches!(self.ad.funk, Funk::Working(false)) {
            self.ad.link = None;
            self.ad.link_since = None;
        }
        // the card is not kept from Windows for ever: ten minutes without a transfer and it goes back
        if let Some(l) = self.ad.link.as_ref().filter(|l| l.wanted()) {
            if self.ad.progress.is_some() {
                self.ad.link_since = Some(std::time::Instant::now());
            } else if self.ad.link_since.is_some_and(|t| t.elapsed().as_secs() >= 600) {
                l.want(false);
                self.ad.link_since = None;
                ctx.toast(Some(Icon::Wifi), tr("AirDrop-Funk pausiert, das WLAN ist wieder da.").to_string());
            }
        }
    }

    fn funk_overlay(&mut self, ctx: &mut Context) {
        if !self.ad.funk_ask {
            return;
        }
        let text = crate::tf!(
            "Machdock richtet das mitgelieferte nekodrop {} ein. Windows fragt dafür nach Administratorrechten.\n\n\
             nekodrop ist ein fremdes Open-Source-Programm. Es übernimmt den WLAN-Treiber dieses PCs und läuft als Systemdienst. \
             Dabei kann das WLAN kurz ausfallen. Der Schalter entfernt es auch wieder und gibt das WLAN an Windows zurück.",
            funk::VERSION
        );
        let picked = alert(ctx, Id::new("airdrop_funk"), &mut self.ad.funk_ask, tr("AirDrop-Funk einschalten?"), &text, &[tr("Abbrechen"), tr("Einschalten")]);
        if picked.is_some() {
            self.ad.funk_ask = false;
            if picked == Some(1) {
                self.funk_switch(true);
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn airdrop_overlay(&mut self, ctx: &mut Context) {
        self.funk_poll(ctx);
        self.funk_overlay(ctx);
        // the other device stopped waiting after a minute: such a question is not shown any more
        while self.ad.asks.front().is_some_and(|r| r.at.elapsed().as_secs() >= 58) && !self.ad.ask_shown {
            self.ad.asks.pop_front();
        }
        if self.ad.asks.front().is_some_and(|r| r.at.elapsed().as_secs() >= 58) {
            self.ad.asks.pop_front();
            self.ad.ask_shown = false;
            self.ad.ask_open = false;
        }
        if self.ad.asks.len() > 3 {
            self.ad.asks.truncate(3);
        }
        let Some(r) = self.ad.asks.front() else { return };
        if !self.ad.ask_shown {
            self.ad.ask_shown = true;
            self.ad.ask_open = true;
        }
        let what = if r.files.is_empty() { count(r.links.len(), tr("Link"), tr("Links")) } else { count(r.files.len(), tr("Datei"), tr("Dateien")) };
        let mut names: Vec<&str> = r.files.iter().chain(&r.links).map(String::as_str).take(4).collect();
        if r.files.len() + r.links.len() > 4 {
            names.push("…");
        }
        let title = crate::tf!("„{}“ möchte dir {} senden", r.from, what);
        let picked = alert(ctx, Id::new("airdrop_ask"), &mut self.ad.ask_open, &title, &names.join("\n"), &[tr("Ablehnen"), tr("Annehmen")]);
        if picked.is_some() || !self.ad.ask_open {
            if let Some(r) = self.ad.asks.pop_front() {
                let _ = r.answer.send(picked == Some(1));
            }
            self.ad.ask_shown = false;
            self.ad.ask_open = false;
            ctx.request_repaint();
        }
    }

    pub(super) fn page_airdrop(&mut self, ui: &mut Ui) {
        ui.heading("AirDrop");
        ui.secondary(tr("Dateien mit Geräten in der Nähe austauschen, ohne Kabel und ohne Konto."));
        ui.space(6.0);

        let running = self.ad.service.is_some();
        let mut on = running;
        let radio = self.ad.service.as_ref().map(|s| s.radio()).unwrap_or_default();
        let shown_as = self.ad.service.as_ref().map(|s| s.name().to_string());
        let folder = inbox();
        let mut rename = false;

        section(ui, tr("Dieser PC"), |ui| {
            SettingsRow::new(tr("Sichtbar und empfangsbereit")).icon(Icon::Share, Color::BLUE).show(ui, |ui| {
                let r = ui.add(Toggle::new(&mut on));
                ui.ctx.access_label(r.id, "AirDrop");
            });
            SettingsRow::new(tr("Name")).icon(Icon::User, Color::INDIGO).show(ui, |ui| {
                let wanted = self.ad.name.trim();
                let differs = shown_as.as_deref().is_some_and(|s| !wanted.is_empty() && s != wanted);
                if differs && ui.add(Button::new(tr("Übernehmen")).small()).clicked() {
                    rename = true;
                }
                let hint = if std::env::var_os("MACHDOCK_DEMO").is_some() { "My PC".to_string() } else { pc_name() };
                ui.add(TextEdit::new(&mut self.ad.name).hint(&hint).width(220.0));
            });
            SettingsRow::new(tr("Empfangene Dateien")).icon(Icon::Folder, Color::TEAL).show(ui, |ui| {
                if ui.add(Button::new(tr("Ordner öffnen")).icon(Icon::Folder)).clicked() {
                    let _ = std::fs::create_dir_all(&folder);
                    open_in_explorer(&folder);
                }
            });
            ui.caption(&crate::ui::shown_path(&folder));
            let clip = self.settings.airdrop_clipboard;
            SettingsRow::new(tr("Empfangenen Text und Links in die Zwischenablage legen")).icon(Icon::Copy, Color::INDIGO).show(ui, |ui| {
                ui.add(Toggle::new(&mut self.settings.airdrop_clipboard));
            });
            if clip != self.settings.airdrop_clipboard {
                save_settings(&self.settings);
            }
            {
                let there = self.ad.funk_there;
                let working = matches!(self.ad.funk, Funk::Working(_));
                // while it works the switch shows where it is going
                let mut on = match self.ad.funk {
                    Funk::Working(to) => to,
                    _ => there || self.ad.funk_ask,
                };
                let was = on;
                SettingsRow::new(tr("AirDrop-Funk für iPhone, iPad und Mac (nekodrop)")).icon(Icon::Wifi, Color::ORANGE).show(ui, |ui| {
                    if working {
                        ui.add(Spinner::new().size(16.0));
                    }
                    ui.add_enabled(!working, |ui| {
                        ui.add(Toggle::new(&mut on));
                    });
                });
                if on != was && !working {
                    if on {
                        self.ad.funk_ask = true;
                    } else if there {
                        self.funk_switch(false);
                    } else {
                        self.ad.funk_ask = false;
                    }
                }
                if let Funk::Failed(e) = &self.ad.funk {
                    ui.caption(&crate::tf!("Das hat nicht geklappt: {}", e));
                }
                ui.caption(match (&self.ad.funk, there, radio.awdl) {
                    (Funk::Working(true), ..) => tr("nekodrop wird eingerichtet. Windows fragt nach Administratorrechten; das WLAN kann kurz ausfallen."),
                    (Funk::Working(false), ..) => tr("nekodrop wird entfernt. Windows fragt nach Administratorrechten."),
                    (_, true, true) => tr("Eingeschaltet: Die Funkverbindung (awdl0) steht, Machdock benutzt sie."),
                    (_, true, false) => tr("Eingerichtet. Machdock steuert den Funk selbst: Schalte AirDrop oben ein, dann steht unter „Verbindung“, ob Apple-Geräte diesen PC gerade sehen."),
                    _ => tr("Apple-Geräte benutzen für AirDrop eine eigene Funkverbindung (AWDL), für die Windows keinen Treiber hat. Machdock bringt dafür das Open-Source-Programm nekodrop mit; der Schalter richtet es ein und entfernt es wieder. Ohne es findet Machdock nur Geräte im selben Netzwerk: andere PCs mit Machdock oder OpenDrop."),
                });
            }
        });

        if on != running {
            if on { self.airdrop_start() } else { self.airdrop_stop() }
            self.settings.airdrop_on = self.ad.service.is_some();
            save_settings(&self.settings);
            ui.ctx.request_repaint();
        } else if rename {
            self.settings.airdrop_name = self.ad.name.trim().to_string();
            save_settings(&self.settings);
            self.airdrop_stop();
            self.airdrop_start();
            ui.ctx.request_repaint();
        }
        if self.ad.service.is_none() {
            ui.card(|ui| {
                ui.align = Align::Center;
                ui.space(10.0);
                let r = ui.allocate(vec2(48.0, 48.0));
                let col = ui.surface.secondary_color();
                ui.painter().icon(r.center(), 40.0, Icon::Share, col);
                ui.subheading(tr("AirDrop ist aus"));
                ui.secondary(tr("Schalte es oben ein, damit andere Geräte diesen PC sehen und du senden kannst."));
                ui.space(10.0);
            });
            return;
        }

        section(ui, tr("Verbindung"), |ui| {
            let link = self.ad.link.as_ref().map(|l| (l.state(), l.wanted())).filter(|(s, _)| s.connected);
            match &link {
                // the card serves Wi-Fi or AirDrop: the user says when
                Some((s, wanted)) if s.on_demand => {
                    let mut on = *wanted;
                    SettingsRow::new(tr("Für iPhone, iPad und Mac sichtbar")).icon(Icon::Wifi, Color::BLUE).show(ui, |ui| {
                        if on && !radio.awdl {
                            ui.add(Spinner::new().size(16.0));
                        } else if on {
                            badge(ui, tr("Bereit"), GREEN);
                        }
                        ui.add(Toggle::new(&mut on));
                    });
                    if on != *wanted {
                        if let Some(l) = &self.ad.link {
                            l.want(on);
                        }
                        self.ad.link_since = on.then(std::time::Instant::now);
                        ui.ctx.request_repaint();
                    }
                    ui.caption(&if on && radio.awdl {
                        tr("Die Funkverbindung zu Apple-Geräten steht. Solange sie an ist, hat dieser PC kein WLAN. Nach 10 Minuten ohne Übertragung schaltet Machdock sie wieder aus.").to_string()
                    } else if on {
                        crate::tf!("Die WLAN-Karte ({}) wechselt zu AirDrop …{}", s.card, if s.detail.is_empty() { String::new() } else { format!(" {}", s.detail) })
                    } else {
                        tr("Deine WLAN-Karte kann in diesem Netz nicht gleichzeitig WLAN und AirDrop. Zum Senden an ein iPhone oder Empfangen von dort hier einschalten: Der PC ist so lange offline, danach kommt das WLAN von selbst zurück.").to_string()
                    });
                }
                _ => {
                    SettingsRow::new(tr("Funk zu iPhone, iPad und Mac")).icon(Icon::Wifi, Color::BLUE).show(ui, |ui| {
                        if radio.awdl { badge(ui, tr("Bereit"), GREEN) } else { badge(ui, tr("Fehlt"), ORANGE) }
                    });
                }
            }
            SettingsRow::new(tr("Bluetooth-Signal zum Aufwecken")).icon(Icon::Bluetooth, Color::INDIGO).show(ui, |ui| {
                if radio.bluetooth { badge(ui, tr("Aktiv"), GREEN) } else { badge(ui, tr("Aus"), ORANGE) }
            });
            SettingsRow::new(tr("Suche im Netzwerk")).icon(Icon::Search, Color::TEAL).show(ui, |ui| {
                if radio.network { badge(ui, tr("Läuft"), GREEN) } else { badge(ui, tr("Aus"), ORANGE) }
            });
        });

        let mut send_to: Option<Peer> = None;
        section(ui, tr("Senden"), |ui| {
            if self.ad.outbox.is_empty() {
                ui.secondary(tr("Wähle Dateien oder ziehe sie in dieses Fenster. Danach auf ein Gerät klicken."));
            }
            let mut remove = None;
            for (i, p) in self.ad.outbox.iter().enumerate() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
                let size = if p.is_dir() { tr("Ordner").to_string() } else { std::fs::metadata(p).map(|m| human_size(m.len())).unwrap_or_default() };
                SettingsRow::new(&name).icon(if p.is_dir() { Icon::Folder } else { Icon::Copy }, Color::BLUE).show(ui, |ui| {
                    if ui.icon_button(Icon::Close).on_hover_text(ui, tr("Entfernen")).clicked() {
                        remove = Some(i);
                    }
                    ui.caption(&size);
                });
            }
            if let Some(i) = remove {
                self.ad.outbox.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.add(Button::new(tr("Dateien wählen …")).icon(Icon::Plus)).clicked() {
                    for p in rfd::FileDialog::new().set_title(tr("Dateien für AirDrop")).pick_files().unwrap_or_default() {
                        self.airdrop_dropped(&p);
                    }
                }
                if ui.add(Button::new(tr("Ordner wählen …")).icon(Icon::Folder)).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title(tr("Ordner für AirDrop")).pick_folder() {
                        self.airdrop_dropped(&p);
                    }
                }
                if ui.add(Button::new(tr("Zwischenablage")).icon(Icon::Copy)).clicked() {
                    // the text goes as a small text file, which every device can take
                    let file = clipboard_file();
                    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                    match clipboard_text() {
                        Some(t) if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&file, &t).is_ok() => {
                            self.ad.outbox.retain(|p| p != &file);
                            self.ad.outbox.push(file);
                        }
                        _ => ui.ctx.toast(Some(Icon::Copy), tr("In der Zwischenablage ist kein Text.").to_string()),
                    }
                }
            });
        });

        section(ui, tr("Geräte in der Nähe"), |ui| {
            if self.ad.peers.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(18.0));
                    ui.secondary(tr("Suche nach Geräten …"));
                });
                ui.caption(tr("Auf dem anderen Gerät muss AirDrop auf „Jeder“ stehen (iPhone: Kontrollzentrum, „Jeder für 10 Minuten“)."));
            }
            let ready = !self.ad.outbox.is_empty() && self.ad.progress.is_none();
            for p in &self.ad.peers {
                let how = if p.awdl { tr("über Apple-Funk") } else { tr("im Netzwerk") };
                let kind = if p.model.is_empty() { how.to_string() } else { format!("{}  ·  {how}", p.model) };
                let phone = p.model.starts_with("iPhone") || p.model.starts_with("iPad");
                SettingsRow::new(&p.name).icon(if phone { Icon::Phone } else { Icon::Window }, Color::BLUE).show(ui, |ui| {
                    if ready {
                        if ui.add(Button::new(tr("Senden")).icon(Icon::Share).prominent()).clicked() {
                            send_to = Some(p.clone());
                        }
                    } else {
                        ui.caption(&kind);
                    }
                });
            }
        });
        if let (Some(p), Some(s)) = (send_to, &self.ad.service) {
            s.send(&p.id, self.ad.outbox.clone());
            self.ad.progress = Some((p.name, 0, 0, true));
        }

        if let Some((peer, done, total, sending)) = &self.ad.progress {
            let text = match (*sending, *total) {
                (true, 0) => crate::tf!("Warte auf {} …", peer),
                (true, t) => crate::tf!("Sende an {}: {} von {}", peer, human_size(*done), human_size(t)),
                (false, _) => crate::tf!("Empfange von {}: {}", peer, human_size(*done)),
            };
            ui.card(|ui| {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(18.0));
                    ui.label(&text);
                });
                if *total > 0 {
                    ui.add(ProgressBar::new((*done as f32 / *total as f32).clamp(0.0, 1.0)).height(5.0));
                }
            });
        }

        if !self.ad.log.is_empty() {
            section(ui, tr("Verlauf"), |ui| {
                for l in &self.ad.log {
                    SettingsRow::new(&l.text).icon(l.icon, l.color).show(ui, |ui| {
                        if let Some(p) = &l.path {
                            if ui.add(Button::new(tr("Zeigen")).icon(Icon::Folder).small()).clicked() {
                                let _ = std::process::Command::new("explorer").arg("/select,").arg(p).spawn();
                            }
                        }
                        if let Some(u) = &l.link {
                            if ui.add(Button::new(tr("Öffnen")).icon(Icon::Link).small()).clicked() {
                                open_link(u);
                            }
                        }
                    });
                }
            });
        }
    }
}

/// `machdock.exe --ui-shot <script>`: runs the window's pages without a window and saves pictures (tests).
/// Steps, separated by `;`: `page:N`, `airdrop` (switch it on, settings untouched), `peer:Name` (a second
/// device in this process), `peer-send:file` (that device offers a file), `wait:ms`, `click:x,y`,
/// `scroll:dy`, `shot:file.png`, `drop:file` (queue a file for sending), `peer-accept` (the second device
/// takes what it is offered).
pub(crate) fn shot(script: &str) -> Result<(), String> {
    HEADLESS.store(true, std::sync::atomic::Ordering::Relaxed);
    use rust_glass::headless::Headless;
    let (w, h) = (1180u32, 860u32);
    let mut host = Headless::new(w, h, 1.0)?;
    let mut app = MachdockApp::new(None);
    app.settings.airdrop_on = false;
    let mut peer: Option<(AirDrop, Receiver<Event>)> = None;
    let mut run = |host: &mut Headless, app: &mut MachdockApp, ms: u64, events: &[rust_glass::input::Event]| {
        host.step(app, 1.0 / 60.0, events);
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(16));
            host.step(app, 1.0 / 60.0, &[]);
        }
    };
    run(&mut host, &mut app, 100, &[]);
    for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (cmd, arg) = step.split_once(':').unwrap_or((step, ""));
        match cmd {
            "page" => app.page = arg.parse().map_err(|_| format!("Seite? {arg}"))?,
            "airdrop" => {
                app.ad.name = "Machdock-Test".into();
                app.airdrop_start();
            }
            "peer" => {
                let (tx, rx) = std::sync::mpsc::channel();
                let dir = std::env::temp_dir().join(format!("machdock-peer-{}", std::process::id()));
                peer = Some((AirDrop::start(Config { name: arg.into(), dir, port: 0, network: true }, tx, || {}).map_err(|e| e.to_string())?, rx));
            }
            "peer-send" => {
                let (p, rx) = peer.as_ref().ok_or("erst peer:")?;
                let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
                let id = loop {
                    let found = rx.try_iter().filter_map(|e| if let Event::Peers(v) = e { v.into_iter().find(|x| x.name == "Machdock-Test") } else { None }).last();
                    if let Some(x) = found {
                        break x.id;
                    }
                    if std::time::Instant::now() > end {
                        return Err("Das zweite Gerät findet Machdock nicht.".into());
                    }
                    run(&mut host, &mut app, 200, &[]);
                };
                p.send(&id, vec![PathBuf::from(arg)]);
            }
            "open" => {
                app.open_path(PathBuf::from(arg));
                let end = std::time::Instant::now() + std::time::Duration::from_secs(600);
                run(&mut host, &mut app, 200, &[]);
                while app.busy.is_some() && std::time::Instant::now() < end {
                    run(&mut host, &mut app, 200, &[]);
                }
                if let Some(e) = &app.error {
                    println!("Fehler: {e}");
                }
                if let Some(o) = &app.opened {
                    for a in &o.apps {
                        println!("App: {} | {:?} | {}", a.name, a.kind, explain(a));
                    }
                }
            }
            "funk-ask" => app.ad.funk_ask = true,
            "funk-state" => {
                app.ad.funk = match arg {
                    "on" => Funk::Working(true),
                    "off" => Funk::Working(false),
                    "failed" => Funk::Failed("Die Prüfsumme stimmt nicht. Die Datei wurde nicht gestartet.".into()),
                    _ => Funk::Idle,
                }
            }
            "drop" => app.airdrop_dropped(Path::new(arg)),
            "peer-accept" => {
                let (_, rx) = peer.as_ref().ok_or("erst peer:")?;
                let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
                let mut got = false;
                while !got {
                    for e in rx.try_iter() {
                        match e {
                            Event::Ask { from, files, answer, .. } => {
                                println!("Zweites Gerät: Anfrage von {from}: {files:?}");
                                let _ = answer.send(true);
                            }
                            Event::Received { paths, .. } => {
                                println!("Zweites Gerät: empfangen {paths:?}");
                                got = true;
                            }
                            _ => {}
                        }
                    }
                    if std::time::Instant::now() > end {
                        return Err("Das zweite Gerät hat nichts empfangen.".into());
                    }
                    run(&mut host, &mut app, 100, &[]);
                }
            }
            "wait" => run(&mut host, &mut app, arg.parse().unwrap_or(500), &[]),
            "click" => {
                let (x, y) = arg.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))).ok_or("click:x,y")?;
                use rust_glass::input::Event as E;
                run(&mut host, &mut app, 60, &[E::PointerMoved(vec2(x, y))]);
                run(&mut host, &mut app, 60, &[E::PointerDown]);
                run(&mut host, &mut app, 300, &[E::PointerUp]);
            }
            "scroll" => run(&mut host, &mut app, 300, &[rust_glass::input::Event::PointerMoved(vec2(700.0, 500.0)), rust_glass::input::Event::Scroll(vec2(0.0, -arg.parse::<f32>().unwrap_or(0.0)))]),
            "shot" => {
                run(&mut host, &mut app, 150, &[]);
                image::save_buffer(arg, &host.pixels(), w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("unbekannter Schritt: {step}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn received_text_and_links_go_to_the_clipboard() {
        let dir = std::env::temp_dir().join(format!("machdock-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (txt, jpg) = (dir.join("Notiz.TXT"), dir.join("Foto.jpg"));
        std::fs::write(&txt, "\u{feff}Hallo vom iPhone\n").unwrap();
        std::fs::write(&jpg, [0xff, 0xd8]).unwrap();
        let link = vec!["https://example.org/a".to_string()];
        assert_eq!(clip_text(&[], &link), Some("https://example.org/a".into()));
        assert_eq!(clip_text(&[txt.clone()], &[]), Some("Hallo vom iPhone".into()));
        // files that are no text, several files, and nothing at all stay off the clipboard
        assert_eq!(clip_text(&[jpg.clone()], &[]), None);
        assert_eq!(clip_text(&[txt.clone(), jpg], &[]), None);
        assert_eq!(clip_text(&[], &[]), None);
        std::fs::write(&txt, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(clip_text(&[txt], &[]), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

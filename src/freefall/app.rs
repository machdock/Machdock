//! The controller (FreefallApp/main.swift's AppDelegate and AppState): tray
//! icon, windows, the brain session, hotkeys, microphone and the overlay.

use super::audio::{self, Mic};
use super::model::{Answer, Model, Status};
use super::overlay::{Ink, InkShape, Overlay, OverlayAct};
use super::state::{self, BuddyState, Memory, Mode, Settings, Step, StepStatus};
use super::surface::{self, Surface};
use super::theme::{self, Theme};
use super::tray::{self, Tray};
use super::win::{self, Ev, Hw, Kind};
use super::{disclosure, history, onboarding, popover, settings};
use crate::brainclient::{self as bc, Client, Geom, In, Out};
use crate::pybrain::BrainInfo;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub const OWNER_TITLE: &str = "Machdock Freefall";
const TIMER_FRAME: usize = 1;
const HK_TALK: i32 = 1;
const HK_OPEN: i32 = 2;
/// Windows-safe stand-ins for ⌃Space and ⇧⌘Space.
pub const TALK_KEY: &str = "Ctrl Space";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum WinId {
    Popover,
    Settings,
    History,
    Onboarding,
    Disclosure,
}

pub struct App {
    pub m: Model,
    info: BrainInfo,
    start: Instant,
    theme: Theme,
    tray: Tray,
    overlay: Overlay,
    popover: Option<Surface>,
    popover_closed_at: f64,
    popover_opened_at: f64,
    windows: Vec<(WinId, Surface)>,
    settings_view: settings::View,
    history_view: history::View,
    onboarding_view: onboarding::View,
    client: Option<Client>,
    geom: Option<std::sync::Arc<std::sync::Mutex<Geom>>>,
    tx: Sender<In>,
    rx: Receiver<In>,
    mic: Option<Mic>,
    audio_tx: Sender<Vec<u8>>,
    audio_rx: Receiver<Vec<u8>>,
    talk_held: bool,
    remembered: Vec<String>,
    insert_pending: bool,
    forced_mode: Option<Mode>,
    autosend: Option<String>,
    esc_down: bool,
    last_frame: f64,
    quit: bool,
}

fn wake() {
    win::wake();
}

impl App {
    pub fn new(dir: PathBuf, info: BrainInfo) -> App {
        let settings = Settings::load(&dir);
        let app_id = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
        let dark = theme::system_dark();
        let (tx, rx) = channel();
        let (audio_tx, audio_rx) = channel();
        let version = info.package_version.clone();
        let mut m = Model {
            dir,
            app_id,
            version,
            settings,
            status: Status::Off,
            note: None,
            label: BuddyState::Idle,
            label_detail: String::new(),
            ask: String::new(),
            listening: false,
            live: false,
            live_detail: String::new(),
            answer: None,
            answer_note: String::new(),
            tasks: state::load_history(),
            session: String::new(),
            memory: Memory::load(),
            pending: vec![],
            waiting_cmd: None,
            confirm_until: None,
            key_error: false,
            brain_provider: String::new(),
            dark,
            mic_ok: audio::available(),
        };
        // Tasks a crashed run left "active" are not running any more.
        for t in m.tasks.iter_mut() {
            if t.state == "active" || t.state == "queued" {
                t.state = "stopped".into();
                if t.ended.is_none() {
                    t.ended = Some(t.started);
                }
            }
        }
        let mut overlay = Overlay::new();
        overlay.visible = m.settings.show_buddy;
        overlay.follow = m.settings.follow_cursor;
        overlay.dark = dark;
        overlay.see_freefall = m.settings.see_freefall;
        overlay.speed = [0.65, 1.0, 1.6][m.settings.cursor_speed.min(2) as usize];
        App {
            m,
            info,
            start: Instant::now(),
            theme: Theme::new(dark),
            tray: Tray::new(),
            overlay,
            popover: None,
            popover_closed_at: -10.0,
            popover_opened_at: -10.0,
            windows: vec![],
            settings_view: settings::View::default(),
            history_view: history::View::default(),
            onboarding_view: onboarding::View::default(),
            client: None,
            geom: None,
            tx,
            rx,
            mic: None,
            audio_tx,
            audio_rx,
            talk_held: false,
            remembered: vec![],
            insert_pending: false,
            forced_mode: None,
            // Test hook: MACHDOCK_BRAIN_AUTOSEND sends one request once connected.
            autosend: std::env::var("MACHDOCK_BRAIN_AUTOSEND").ok().filter(|t| !t.is_empty()),
            esc_down: false,
            last_frame: 0.0,
            quit: false,
        }
    }

    fn time(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Start-up: tray icon, hotkeys, overlay; onboarding on the first run, else connect.
    pub fn launch(&mut self) {
        self.refresh_tray();
        register_hotkeys();
        win::set_timer(TIMER_FRAME, 16);
        // Test hook: MACHDOCK_BRAIN_TAB=1 opens Settings, =2 History, =3 the popover.
        match std::env::var("MACHDOCK_BRAIN_TAB").ok().as_deref() {
            Some("1") => self.show(WinId::Settings),
            Some("2") => self.show(WinId::History),
            Some("3") => self.toggle_popover(),
            Some("4") => self.show(WinId::Onboarding),
            Some("5") => self.show(WinId::Disclosure),
            // 6: the companion's confirm pill and guide ink, without a brain.
            Some("6") => {
                let now = self.time();
                let (x, y) = win::cursor();
                let (x, y) = (x as f32, y as f32);
                let s = win::scale_at(x as i32, y as i32);
                self.overlay.set_state(BuddyState::Waiting, Some("Waiting for you".into()), now);
                self.overlay.request_confirm("preview", "Press Search", 8.0, now);
                let until = now + 30.0;
                let color = self.theme.canopy;
                self.overlay.draw_ink(Ink { shape: InkShape::Circle, rect: (x + 220.0 * s, y + 120.0 * s, 90.0 * s, 90.0 * s), color, until });
                self.overlay.draw_ink(Ink { shape: InkShape::Label("Start button".into()), rect: (x + 265.0 * s, y + 230.0 * s, 0.0, 0.0), color, until });
            }
            _ => {}
        }
        if !self.m.settings.onboarded {
            self.show(WinId::Onboarding);
        } else {
            self.connect();
        }
    }

    // -----------------------------------------------------------------------
    // Events
    // -----------------------------------------------------------------------

    pub fn on_event(&mut self, ev: Ev) {
        match &ev {
            Ev::Timer(TIMER_FRAME) => self.frame(),
            Ev::Wake => self.pump(),
            Ev::Reopen => {
                if !self.m.settings.onboarded {
                    self.show(WinId::Onboarding);
                } else {
                    self.open_popover();
                }
            }
            Ev::Tray(code) => self.on_tray(*code),
            Ev::Hotkey(id) => self.on_hotkey(*id),
            Ev::Close(h) => self.close_hw(*h),
            Ev::Dpi => self.redraw_all(),
            Ev::Activate(h, false) => {
                // Ignore the deactivation that can follow right after opening
                // (focus still moving from the previous foreground app).
                if self.popover.as_ref().is_some_and(|p| p.hw == *h) && self.time() - self.popover_opened_at > 0.35 {
                    self.close_popover();
                    return;
                }
                self.feed(&ev);
            }
            _ => {
                if let Some(h) = hw_of(&ev)
                    && self.overlay.is_overlay(h)
                {
                    feed_overlay(&mut self.overlay, &ev);
                    return;
                }
                self.feed(&ev);
            }
        }
        if self.quit {
            self.shutdown();
        }
    }

    fn feed(&mut self, ev: &Ev) {
        let mut hit = None;
        if let Some(p) = self.popover.as_mut()
            && p.feed(ev)
        {
            hit = Some(WinId::Popover);
        }
        for (id, s) in self.windows.iter_mut() {
            if s.feed(ev) {
                hit = Some(*id);
            }
        }
        if let Some(id) = hit {
            self.render(id);
        }
    }

    fn on_tray(&mut self, code: u32) {
        match code {
            // NOTIFYICON_VERSION_4 sends WM_LBUTTONUP *and* NIN_SELECT for one
            // click: handling both opened and immediately closed the popover.
            tray::CLICK | tray::KEYSELECT => {
                if self.time() - self.popover_closed_at < 0.3 {
                    return;
                }
                self.toggle_popover();
            }
            tray::CONTEXT | tray::RBUTTONUP => {
                let items = [(1, "Check for Updates…", false), (0, "", false), (2, "Settings…", false), (0, "", false), (3, "Quit Freefall", false)];
                match win::popup_menu(&items, win::cursor()) {
                    1 => super::sys::open_uri("https://github.com/walidboulanouar/freefall/releases"),
                    2 => self.show(WinId::Settings),
                    3 => self.quit = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn on_hotkey(&mut self, id: i32) {
        match id {
            HK_TALK => {
                if !self.talk_held {
                    self.talk_held = true;
                    self.start_listening();
                }
            }
            HK_OPEN => self.open_popover(),
            _ => {}
        }
    }

    /// 60 Hz: overlay animation, held keys, animated windows.
    fn frame(&mut self) {
        let now = self.time();
        // Talk keys released?
        if self.talk_held && !(super::sys::ctrl() && super::sys::key_down(0x20)) {
            self.talk_held = false;
            self.stop_listening();
        }
        // Esc cancels a confirmation (Esc twice stops a task; brainclient handles that).
        let esc = super::sys::key_down(0x1B);
        if esc && !self.esc_down && self.overlay.confirm.is_some() {
            self.overlay.answer_confirm(false, now, true);
        }
        if esc && !self.esc_down && !self.overlay.ink.is_empty() && self.overlay.confirm.is_none() {
            self.overlay.clear_ink();
        }
        self.esc_down = esc;
        if let Some(mic) = &self.mic {
            self.overlay.raw_level = mic.level.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0;
        } else {
            self.overlay.raw_level = 0.0;
        }
        self.overlay.advance(now);
        for a in self.overlay.take_acts() {
            match a {
                OverlayAct::Stop => self.stop(),
                OverlayAct::Confirm(id, ok) => {
                    self.send(Out::Confirm { id, approved: ok });
                    self.m.confirm_until = None;
                    if let Some(cmd) = self.m.waiting_cmd.take()
                        && let Some((i, j)) = state::step_index(&self.m.tasks, &self.m.session, &cmd)
                    {
                        self.m.tasks[i].steps[j].status = if ok { StepStatus::Active } else { StepStatus::Failed };
                    }
                }
            }
        }
        // ~30 fps when nothing moves fast, 60 while flying or counting down.
        if now - self.last_frame >= 1.0 / 31.0 || self.overlay.confirm.is_some() || self.listening_or_busy() {
            self.last_frame = now;
            let t = self.theme;
            self.overlay.render(&t, now);
        }
        let ids: Vec<WinId> = self.windows.iter().filter(|(_, s)| s.animate || s.dirty).map(|(i, _)| *i).collect();
        for id in ids {
            self.render(id);
        }
        if self.popover.as_ref().is_some_and(|p| p.animate || p.dirty) {
            self.render(WinId::Popover);
        }
    }

    fn listening_or_busy(&self) -> bool {
        self.m.listening || matches!(self.overlay.state, BuddyState::Working | BuddyState::Thinking)
    }

    // -----------------------------------------------------------------------
    // Windows
    // -----------------------------------------------------------------------

    fn size_of(id: WinId) -> (f32, f32) {
        match id {
            WinId::Popover => (popover::WIDTH, 420.0),
            WinId::Settings => (settings::W, settings::H),
            WinId::History => (history::W, history::H),
            WinId::Onboarding => (onboarding::W, onboarding::H),
            WinId::Disclosure => (disclosure::W, disclosure::H),
        }
    }

    fn title_of(id: WinId) -> &'static str {
        match id {
            WinId::Popover => "Freefall",
            WinId::Settings => "Settings",
            WinId::History => "History",
            WinId::Onboarding => "Freefall",
            WinId::Disclosure => "What Freefall sends",
        }
    }

    fn show(&mut self, id: WinId) {
        self.close_popover();
        if let Some((_, s)) = self.windows.iter_mut().find(|(i, _)| *i == id) {
            if win::is_minimized(s.hw) {
                win::restore(s.hw);
            }
            s.show(true);
            return;
        }
        match id {
            WinId::Settings => {
                self.settings_view.fields.insert("model", self.m.settings.model.clone());
                self.settings_view.memory = None;
            }
            WinId::Onboarding => {
                self.onboarding_view = onboarding::View::default();
            }
            _ => {}
        }
        let (w, h) = Self::size_of(id);
        let mut s = Surface::new(Kind::App, Self::title_of(id), w, h, super::comps::MARGIN);
        s.center_on_screen();
        set_window_icon(s.hw, &self.m.dir);
        self.windows.push((id, s));
        self.render(id);
        if let Some((_, s)) = self.windows.iter_mut().find(|(i, _)| *i == id) {
            s.show(true);
        }
    }

    fn close(&mut self, id: WinId) {
        if let Some(pos) = self.windows.iter().position(|(i, _)| *i == id) {
            let (_, s) = self.windows.remove(pos);
            s.destroy();
        }
        if id == WinId::Settings || id == WinId::Onboarding {
            self.m.save_settings();
        }
    }

    fn close_hw(&mut self, h: Hw) {
        if self.popover.as_ref().is_some_and(|p| p.hw == h) {
            self.close_popover();
            return;
        }
        if let Some(id) = self.windows.iter().find(|(_, s)| s.hw == h).map(|(i, _)| *i) {
            self.window_closed(id);
        }
    }

    /// A window's close button: onboarding and the disclosure have side effects.
    fn window_closed(&mut self, id: WinId) {
        self.close(id);
        if id == WinId::Onboarding && self.m.settings.onboarded {
            self.connect();
        }
    }

    fn redraw_all(&mut self) {
        for (_, s) in self.windows.iter_mut() {
            s.dirty = true;
        }
        if let Some(p) = self.popover.as_mut() {
            p.dirty = true;
        }
    }

    fn toggle_popover(&mut self) {
        if self.popover.as_ref().is_some_and(|p| p.visible()) {
            self.close_popover();
        } else {
            self.open_popover();
        }
    }

    fn open_popover(&mut self) {
        if self.popover.is_none() {
            let (w, h) = Self::size_of(WinId::Popover);
            self.popover = Some(Surface::new(Kind::Popover, "Freefall", w, h, 30.0));
        }
        // Lay out once to learn the height, then place it at the tray icon.
        self.render(WinId::Popover);
        self.place_popover();
        self.render(WinId::Popover);
        if let Some(p) = &mut self.popover {
            p.st.want_focus = Some(super::ui::id("askfield"));
            p.show(true);
            p.dirty = true;
        }
        self.popover_opened_at = self.time();
    }

    fn place_popover(&mut self) {
        let anchor = self.tray.rect();
        let Some(p) = self.popover.as_mut() else { return };
        let (cx, cy) = win::cursor();
        let (ax, ay, top_edge) = match anchor {
            Some(r) => ((r.left + r.right) / 2, r.top, r.bottom),
            None => (cx, cy, cy),
        };
        let wa = win::work_area_at(ax, ay);
        let s = win::scale_at(ax, ay);
        let w = (p.w * s) as i32;
        let h = (p.h * s) as i32;
        let gap = (8.0 * s) as i32;
        let mut x = ax - w / 2;
        x = x.clamp(wa.left + gap, (wa.right - w - gap).max(wa.left));
        // Taskbar at the bottom: above the icon; at the top: below it.
        let y = if ay > (wa.top + wa.bottom) / 2 { (ay.min(wa.bottom)) - h - gap } else { top_edge.max(wa.top) + gap };
        p.place_content(x, y.clamp(wa.top, (wa.bottom - h).max(wa.top)));
    }

    fn close_popover(&mut self) {
        if let Some(p) = &self.popover
            && p.visible()
        {
            p.hide();
            self.popover_closed_at = self.time();
        }
    }

    fn render(&mut self, id: WinId) {
        let now = self.time();
        let theme = self.theme;
        match id {
            WinId::Popover => {
                let Some(mut p) = self.popover.take() else { return };
                let (h, acts) = p.render(&theme, now, |ui| popover::draw(ui, &mut self.m, TALK_KEY));
                if (h - p.h).abs() > 0.5 {
                    // Keep the bottom edge (it sits above the taskbar) when the height changes.
                    let s = p.scale();
                    let dy = ((h - p.h) * s) as i32;
                    p.h = h;
                    p.pos.1 -= dy;
                    p.render(&theme, now, |ui| popover::draw(ui, &mut self.m, TALK_KEY));
                }
                self.popover = Some(p);
                for a in acts {
                    self.popover_act(a);
                }
            }
            _ => {
                let Some(pos) = self.windows.iter().position(|(i, _)| *i == id) else { return };
                let mut s = self.windows.remove(pos).1;
                surface::sync_pos(&mut s);
                let active = win::foreground() == s.hw;
                let mut out = Vec::new();
                match id {
                    WinId::Settings => {
                        let acts = s.render(&theme, now, |ui| settings::draw(ui, &mut self.settings_view, &mut self.m, active));
                        out.extend(acts.into_iter().map(WinAct::Settings));
                    }
                    WinId::History => {
                        let acts = s.render(&theme, now, |ui| history::draw(ui, &mut self.history_view, &self.m, active));
                        out.extend(acts.into_iter().map(WinAct::History));
                    }
                    WinId::Onboarding => {
                        let acts = s.render(&theme, now, |ui| onboarding::draw(ui, &mut self.onboarding_view, &mut self.m, active));
                        if self.onboarding_view.guide_start.is_some() {
                            s.animate = true;
                        }
                        out.extend(acts.into_iter().map(WinAct::Onboarding));
                    }
                    WinId::Disclosure => {
                        let acts = s.render(&theme, now, |ui| disclosure::draw(ui, &mut self.m, active));
                        out.extend(acts.into_iter().map(WinAct::Disclosure));
                    }
                    WinId::Popover => {}
                }
                self.windows.insert(pos.min(self.windows.len()), (id, s));
                for a in out {
                    self.window_act(id, a);
                }
            }
        }
    }

    fn minimize(&self, id: WinId) {
        if let Some((_, s)) = self.windows.iter().find(|(i, _)| *i == id) {
            win::minimize(s.hw);
        }
    }

    fn popover_act(&mut self, a: popover::Act) {
        use popover::Act as P;
        match a {
            P::Ask(t) => self.ask(&t, false),
            P::Mic => {
                if self.m.listening {
                    self.stop_listening();
                } else {
                    self.start_listening();
                }
            }
            P::Live(on) => self.set_live(on),
            P::Mode(md) => {
                self.m.settings.mode = md;
                self.m.save_settings();
                self.mode_changed();
            }
            P::Settings => self.show(WinId::Settings),
            P::SettingsPane(i) => {
                self.settings_view.pane = i;
                self.show(WinId::Settings);
            }
            P::History => self.show(WinId::History),
            P::Quit => self.quit = true,
            P::Retry => self.reconnect(),
            P::Dismiss => {
                self.m.answer = None;
                self.m.answer_note.clear();
            }
            P::Copy => {
                if let Some(a) = &self.m.answer {
                    self.m.answer_note = if super::sys::set_text(&a.text) { "Copied" } else { "Could not copy" }.into();
                }
            }
            P::Insert => self.insert_answer(),
            P::CopyReport => {
                let r = self.report();
                self.m.answer_note = if super::sys::set_text(&r) { "Copied" } else { "Could not copy" }.into();
            }
            P::Stop => self.stop(),
            P::UseOffer(p) => {
                let pr = state::provider(p);
                self.m.settings.provider = pr.name.into();
                self.m.settings.model = pr.default_model.into();
                self.m.save_settings();
                self.reconnect();
            }
            P::Close => self.close_popover(),
        }
        if let Some(p) = self.popover.as_mut() {
            p.dirty = true;
        }
    }

    fn window_act(&mut self, id: WinId, a: WinAct) {
        match a {
            WinAct::Settings(a) => {
                use settings::Act as S;
                match a {
                    S::Close => self.close(id),
                    S::Minimize => self.minimize(id),
                    S::BrainChanged => {
                        self.m.save_settings();
                        if self.client.is_some() || self.m.status == Status::Unreachable {
                            self.reconnect();
                        }
                    }
                    S::Retry => self.reconnect(),
                    S::RunOnboarding => {
                        self.close(WinId::Settings);
                        self.close(WinId::Onboarding);
                        self.show(WinId::Onboarding);
                    }
                    S::CopyReport => {
                        let r = self.report();
                        self.settings_view.report_note = if super::sys::set_text(&r) { "Copied" } else { "Could not copy" }.into();
                    }
                    S::ClearMemory => {
                        Memory::clear();
                        self.m.memory = Memory::default();
                        self.send(Out::Memory(String::new()));
                    }
                    S::SeeFreefall(on) => self.overlay.set_see_freefall(on),
                    S::ModeChanged => self.mode_changed(),
                    S::TestReply => self.overlay.say("This is how a reply sounds.", self.time()),
                }
                self.apply_settings();
            }
            WinAct::History(a) => match a {
                history::Act::Close => self.close(id),
                history::Act::Minimize => self.minimize(id),
                history::Act::Replay(title) => {
                    self.m.settings.mode = Mode::DryRun;
                    self.m.save_settings();
                    self.mode_changed();
                    self.ask(&title, true);
                }
                history::Act::CopyLog(log) => {
                    super::sys::set_text(&log);
                }
            },
            WinAct::Onboarding(a) => match a {
                onboarding::Act::Close => {
                    self.m.save_settings();
                    self.close(id);
                }
                onboarding::Act::Minimize => self.minimize(id),
                onboarding::Act::Finish => {
                    self.m.settings.onboarded = true;
                    self.m.save_settings();
                    self.close(id);
                    self.apply_settings();
                    self.connect();
                }
                onboarding::Act::AcceptDisclosure => self.accept_disclosure(false),
                onboarding::Act::BrainChanged => {
                    self.m.save_settings();
                    if self.client.is_some() {
                        self.reconnect();
                    }
                }
                onboarding::Act::InstantDemo => {
                    self.forced_mode = Some(Mode::DryRun);
                    self.reconnect();
                    self.ask("scroll down", false);
                }
            },
            WinAct::Disclosure(a) => match a {
                disclosure::Act::Close => self.close(id),
                disclosure::Act::Minimize => self.minimize(id),
                disclosure::Act::Accept => self.accept_disclosure(true),
                disclosure::Act::Changed => self.m.save_settings(),
            },
        }
        if let Some((_, s)) = self.windows.iter_mut().find(|(i, _)| *i == id) {
            s.dirty = true;
        }
    }

    fn apply_settings(&mut self) {
        let s = &self.m.settings;
        self.overlay.visible = s.show_buddy;
        self.overlay.follow = s.follow_cursor;
        self.overlay.speed = [0.65, 1.0, 1.6][s.cursor_speed.min(2) as usize];
        self.m.save_settings();
        self.refresh_tray();
    }

    fn refresh_tray(&mut self) {
        let tip = format!("{}\nHold {} to talk.", self.m.menu_bar_title(), TALK_KEY.replace(' ', "+"));
        let running = self.m.active();
        self.tray.update(running, &tip);
    }

    // -----------------------------------------------------------------------
    // Brain
    // -----------------------------------------------------------------------

    fn accept_disclosure(&mut self, connect: bool) {
        self.m.settings.consent = Some(self.m.recipients());
        self.m.save_settings();
        self.close(WinId::Disclosure);
        if connect {
            self.connect();
        }
    }

    fn connect(&mut self) {
        if self.client.is_some() {
            return;
        }
        if !self.m.settings.disclosure_accepted() {
            if !self.windows.iter().any(|(i, _)| *i == WinId::Onboarding) {
                self.show(WinId::Disclosure);
            }
            return;
        }
        let mode = self.forced_mode.unwrap_or_else(|| self.m.settings.effective_mode());
        let memory = if self.m.settings.memory_enabled { self.m.memory.context() } else { String::new() };
        let cfg = bc::Config {
            install_dir: self.m.dir.clone(),
            info: self.info.clone(),
            app_id: self.m.app_id.clone(),
            provider: self.m.settings.spec(),
            mode: bc_mode(mode),
            drive_consent: self.m.settings.drive_consent,
            confirmations: self.m.settings.confirm_risky,
            memory,
        };
        self.m.status = Status::Connecting;
        self.m.note = Some("Starting the brain".into());
        let c = Client::start(cfg, self.tx.clone(), wake);
        self.geom = Some(c.geom.clone());
        self.client = Some(c);
        self.redraw_all();
    }

    fn reconnect(&mut self) {
        self.client = None;
        self.m.status = Status::Off;
        self.connect();
    }

    fn mode_changed(&mut self) {
        let mode = self.forced_mode.unwrap_or_else(|| self.m.settings.effective_mode());
        if self.client.is_some() {
            self.send(Out::SetMode { mode: bc_mode(mode), consent: self.m.settings.drive_consent });
        }
    }

    fn send(&self, m: Out) {
        if let Some(c) = &self.client {
            c.send(m);
        }
    }

    fn ask(&mut self, text: &str, replay: bool) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if self.client.is_some() && self.m.status == Status::Ready {
            self.send(Out::Text { text: t.to_string(), replay });
        } else {
            self.m.pending.push(if replay { format!("\u{1}{t}") } else { t.to_string() });
            if self.m.status != Status::Connecting {
                self.connect();
            }
        }
        self.close_popover();
    }

    fn stop(&mut self) {
        self.m.pending.clear();
        self.send(Out::Stop);
    }

    fn set_live(&mut self, on: bool) {
        if on {
            if self.m.settings.voice_local {
                self.overlay.show_error("Live is off while voice stays on this PC", self.time());
                return;
            }
            self.send(Out::LiveStart { speak: self.m.settings.reply_voice });
            self.m.live = true;
            self.m.live_detail = "Listening and watching".into();
            if self.mic.is_none() {
                self.open_mic();
            }
        } else {
            self.send(Out::LiveStop);
            self.m.live = false;
            if !self.talk_held {
                self.close_mic();
            }
        }
    }

    fn open_mic(&mut self) -> bool {
        match Mic::start(self.audio_tx.clone(), wake) {
            Ok(m) => {
                self.mic = Some(m);
                true
            }
            Err(e) => {
                self.overlay.show_error(&e, self.time());
                false
            }
        }
    }

    fn close_mic(&mut self) {
        if let Some(m) = self.mic.take() {
            m.stop();
        }
    }

    fn start_listening(&mut self) {
        if self.client.is_none() || self.m.status != Status::Ready {
            self.connect();
        }
        if self.mic.is_none() && !self.open_mic() {
            return;
        }
        self.m.listening = true;
        let now = self.time();
        self.overlay.set_state(BuddyState::Listening, Some("Listening".into()), now);
        self.refresh_tray();
    }

    fn stop_listening(&mut self) {
        if !self.m.listening {
            return;
        }
        self.m.listening = false;
        // Push the last audio, then end the utterance.
        self.pump_audio();
        if !self.m.live {
            self.close_mic();
            self.pump_audio();
        }
        let (x, y) = win::cursor();
        self.send(Out::AudioEnd { pointer: (x, y) });
        let now = self.time();
        self.overlay.set_state(BuddyState::Thinking, Some("Thinking".into()), now);
        self.refresh_tray();
    }

    fn pump_audio(&mut self) {
        while let Ok(chunk) = self.audio_rx.try_recv() {
            if self.m.listening || self.m.live {
                self.send(Out::Audio(chunk));
            }
        }
    }

    fn insert_answer(&mut self) {
        let Some(a) = self.m.answer.clone() else { return };
        if self.client.is_none() || self.m.status != Status::Ready {
            self.m.answer_note = "Not connected to the brain.".into();
            return;
        }
        self.close_popover();
        self.send(Out::AnswerInsert(a.text));
        self.insert_pending = true;
        self.m.answer_note = "Inserting".into();
    }

    /// Messages from the brain client.
    fn pump(&mut self) {
        self.pump_audio();
        while let Ok(msg) = self.rx.try_recv() {
            self.on_brain(msg);
        }
        self.refresh_tray();
        self.redraw_all();
    }

    fn on_brain(&mut self, msg: In) {
        let now = self.time();
        match msg {
            In::Starting(s) => {
                self.m.status = Status::Connecting;
                self.m.note = Some(s);
            }
            In::Connected { provider, session } => {
                let was_lost = self.m.status == Status::Unreachable;
                self.m.status = Status::Ready;
                self.m.note = None;
                self.m.brain_provider = provider;
                self.m.session = session;
                self.remembered.clear();
                if was_lost {
                    self.overlay.say("Back online", now);
                }
                for t in std::mem::take(&mut self.m.pending) {
                    match t.strip_prefix('\u{1}') {
                        Some(r) => self.send(Out::Text { text: r.to_string(), replay: true }),
                        None => self.send(Out::Text { text: t, replay: false }),
                    }
                }
                if let Some(t) = self.autosend.take() {
                    self.send(Out::Text { text: t, replay: false });
                }
                if self.m.live {
                    self.send(Out::LiveStart { speak: self.m.settings.reply_voice });
                }
            }
            In::Failed(e) => {
                self.client = None;
                self.geom = None;
                self.m.status = Status::Unreachable;
                self.m.note = Some(e.clone());
                self.overlay.show_error("Can't reach the brain", now);
                self.m.label = BuddyState::Idle;
                for t in self.m.tasks.iter_mut() {
                    if t.state == "active" {
                        t.state = "stopped".into();
                        t.ended = Some(state::now());
                    }
                }
            }
            In::CommandStarted { cmd_id, line, mode, target, geom } => {
                self.command_started(&cmd_id, &line, &mode, target, &geom, now);
            }
            In::Command { cmd_id, line, mode, ran, error, via } => {
                let ok = error.is_none();
                let mut s = state::step_index(&self.m.tasks, &self.m.session, &cmd_id)
                    .map(|(i, j)| self.m.tasks[i].steps[j].clone())
                    .unwrap_or_else(|| Step::new(&cmd_id, &line, StepStatus::Active));
                s.status = if ok { StepStatus::Done } else { StepStatus::Failed };
                s.ok = Some(ok);
                s.via = Some(via.to_string());
                state::record_step(&mut self.m.tasks, &self.m.session, s);
                state::save_history(&self.m.tasks, &self.m.session);
                if self.insert_pending && line.trim_start().starts_with("type") {
                    self.insert_pending = false;
                    self.m.answer_note = if !ok { "Insert did not run" } else if mode == "dry-run" || !ran { "Dry run: planned, nothing typed" } else { "Inserted" }.into();
                }
                if let Some(e) = error
                    && !e.is_empty()
                    && mode != "guide"
                {
                    let (short, _) = state::error_notice("", &e);
                    let _ = short;
                }
            }
            In::Event(kind, data) => self.on_event_brain(&kind, &data, now),
        }
    }

    fn command_started(&mut self, cmd_id: &str, line: &str, mode: &str, target: Option<(f64, f64)>, geom: &Geom, now: f64) {
        let verb = line.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let ink_verbs = ["point", "circle", "arrow", "highlight", "clear", "box", "label"];
        if !ink_verbs.contains(&verb.as_str()) {
            state::record_step(&mut self.m.tasks, &self.m.session, Step::new(cmd_id, line, StepStatus::Active));
        }
        // Guide ink (v1 lines) and the buddy flying to each target.
        if ink_verbs.contains(&verb.as_str()) {
            self.guide_ink(&verb, line, target, geom, now);
        } else if let Some((x, y)) = target {
            let p = geom.to_screen(x, y);
            if mode != "drive" {
                self.overlay.fly((p.0 as f32, p.1 as f32), now);
            }
        }
    }

    fn guide_ink(&mut self, verb: &str, line: &str, target: Option<(f64, f64)>, g: &Geom, now: f64) {
        if verb == "clear" {
            self.overlay.clear_ink();
            return;
        }
        let rest = line.trim_start()[verb.len()..].trim();
        let mut nums = vec![];
        let mut words = vec![];
        for tok in rest.split_whitespace() {
            match tok.trim_matches(',').parse::<f64>() {
                Ok(v) if words.is_empty() => nums.push(v),
                _ => words.push(tok),
            }
        }
        let label = words.join(" ").trim_matches('"').to_string();
        let color = self.theme.canopy;
        let until = now + super::overlay::GUIDE_INK_SECONDS;
        let pt = |x: f64, y: f64| {
            let p = g.to_screen(x, y);
            (p.0 as f32, p.1 as f32)
        };
        match verb {
            "point" => {
                let p = match (target, nums.as_slice()) {
                    (Some((x, y)), _) => pt(x, y),
                    (None, [x, y, ..]) => pt(*x, *y),
                    _ => return,
                };
                self.overlay.point(p, now);
                let s = win::scale_at(p.0 as i32, p.1 as i32);
                if !label.is_empty() {
                    self.overlay.draw_ink(Ink { shape: InkShape::Label(label), rect: (p.0, p.1 + 34.0 * s, 0.0, 0.0), color, until });
                }
            }
            "circle" if nums.len() >= 3 => {
                let c = pt(nums[0], nums[1]);
                let r = g.len(nums[2]) as f32;
                self.overlay.draw_ink(Ink { shape: InkShape::Circle, rect: (c.0 - r, c.1 - r, 2.0 * r, 2.0 * r), color, until });
            }
            "arrow" if nums.len() >= 4 => {
                let a = pt(nums[0], nums[1]);
                let b = pt(nums[2], nums[3]);
                self.overlay.draw_ink(Ink { shape: InkShape::Arrow(b), rect: (a.0, a.1, 0.0, 0.0), color, until });
            }
            "highlight" | "box" if nums.len() >= 4 => {
                let a = pt(nums[0], nums[1]);
                let (w, h) = (g.len(nums[2]) as f32, g.len(nums[3]) as f32);
                self.overlay.draw_ink(Ink { shape: InkShape::Highlight, rect: (a.0, a.1, w, h), color, until });
            }
            _ => {}
        }
    }

    fn on_event_brain(&mut self, kind: &str, d: &serde_json::Value, now: f64) {
        let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
        match kind {
            "computer.label.updated" => {
                let label = s("label");
                let detail = d["detail"].as_str();
                let shown = if label == "Listening" && !self.m.listening && !self.m.live { "Idle".to_string() } else { label.clone() };
                self.overlay.set_label(&shown, detail, now);
                self.m.label = BuddyState::from_label(&shown);
                self.m.label_detail = detail.unwrap_or("").to_string();
            }
            "say" => {
                let t = s("text");
                if !t.is_empty() {
                    self.overlay.say(&t, now);
                    self.m.answer = Some(Answer { text: t, problem: false });
                    self.m.answer_note.clear();
                }
            }
            "task.updated" => {
                let id = s("task_id");
                let st = s("state");
                let title = s("title");
                let notes = d["notes"].as_array().map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_string)).collect());
                let mode = self.forced_mode.unwrap_or_else(|| self.m.settings.effective_mode());
                state::task_update(&mut self.m.tasks, &self.m.session, mode.wire(), &id, &st, &title, notes);
                let origin_user = d["origin"].as_str().is_none_or(|o| o == "user");
                if self.m.settings.memory_enabled && origin_user && st == "active" && self.forced_mode.is_none() && !self.remembered.contains(&id) {
                    self.remembered.push(id.clone());
                    self.m.memory.record(&title);
                    let ctx = self.m.memory.context();
                    self.send(Out::Memory(ctx));
                }
                state::save_history(&self.m.tasks, &self.m.session);
                if st == "done" && self.overlay.state != BuddyState::Error {
                    self.overlay.set_state(BuddyState::Done, Some("Done".into()), now);
                }
                if (st == "done" || st == "stopped" || st == "failed") && self.forced_mode.take().is_some() {
                    self.mode_changed();
                }
            }
            "clock.report" => {
                let cmd = s("cmd_id");
                if let Some((i, j)) = state::step_index(&self.m.tasks, &self.m.session, &cmd) {
                    let st = &mut self.m.tasks[i].steps[j];
                    st.see = d["obs"].as_f64();
                    st.send = d["net"].as_f64();
                    st.think = d["inf"].as_f64();
                    st.act = d["disp"].as_f64();
                    st.app = d["app"].as_f64();
                    st.check = d["fb"].as_f64();
                    state::save_history(&self.m.tasks, &self.m.session);
                }
            }
            "confirm.request" => {
                let id = s("confirm_id");
                let summary = s("summary");
                let asked = d["countdown_s"].as_f64().unwrap_or(0.0);
                let limit = self.m.settings.countdown as f64;
                let wait = if asked.is_finite() && asked > 0.0 { asked.min(limit) } else { limit };
                self.overlay.request_confirm(&id, &summary, wait, now);
                self.m.confirm_until = Some(state::now() + wait);
                if let Some(cmd) = d["cmd_id"].as_str() {
                    self.m.waiting_cmd = Some(cmd.to_string());
                    if let Some((i, j)) = state::step_index(&self.m.tasks, &self.m.session, cmd) {
                        self.m.tasks[i].steps[j].status = StepStatus::Waiting;
                    } else {
                        let mut st = Step::new(cmd, &summary, StepStatus::Waiting);
                        st.text = summary.clone();
                        state::record_step(&mut self.m.tasks, &self.m.session, st);
                    }
                }
                self.m.label = BuddyState::Waiting;
            }
            "computer.safety.started" => {
                if let (Some(x), Some(y), Some(g)) = (d["target"]["x"].as_f64(), d["target"]["y"].as_f64(), self.geom.as_ref())
                    && let Ok(g) = g.lock()
                {
                    let p = g.to_screen(x, y);
                    self.overlay.fly((p.0 as f32, p.1 as f32), now);
                }
            }
            "computer.safety.finished" => {
                if d["outcome"].as_str() == Some("block") {
                    let r = d["reason"].as_str().unwrap_or("Blocked for safety");
                    self.overlay.show_error(r, now);
                }
            }
            "ink.draw" => {
                let shape = s("shape");
                if shape == "clear" {
                    self.overlay.clear_ink();
                    return;
                }
                let Some(g) = self.geom.as_ref().and_then(|g| g.lock().ok().map(|g| *g)) else { return };
                let p = &d["params"];
                let x = p["x"].as_f64().unwrap_or(0.0);
                let y = p["y"].as_f64().unwrap_or(0.0);
                let w = p["w"].as_f64().or_else(|| p["r"].as_f64().map(|r| r * 2.0)).unwrap_or(40.0);
                let h = p["h"].as_f64().unwrap_or(w);
                let a = g.to_screen(x, y);
                let b = g.to_screen(x + w, y + h);
                let until = now + d["ttl_ms"].as_f64().unwrap_or(1200.0) / 1000.0;
                let rect = (a.0 as f32, a.1 as f32, (b.0 - a.0) as f32, (b.1 - a.1) as f32);
                let sh = match shape.as_str() {
                    "circle" => InkShape::Circle,
                    "rect" => InkShape::Rect,
                    "arrow" | "line" => InkShape::Arrow((b.0 as f32, b.1 as f32)),
                    "text" => InkShape::Text(p["text"].as_str().unwrap_or("").to_string()),
                    _ => InkShape::Point,
                };
                self.overlay.draw_ink(Ink { shape: sh, rect, color: self.theme.canopy, until });
            }
            "live.state" => {
                let on = d["on"].as_bool().unwrap_or(false);
                self.m.live = on;
                if !on && !self.talk_held {
                    self.close_mic();
                }
                if let Some(e) = d["error"].as_str() {
                    self.overlay.show_error(e, now);
                }
                self.m.live_detail = d["provider"].as_str().map(|p| format!("Listening and watching · {p}")).unwrap_or_default();
            }
            "live.transcript" => {
                let t = s("text");
                if s("role") == "user" {
                    self.overlay.transcript(&t, now);
                } else {
                    self.overlay.say(&t, now);
                }
            }
            "error" => {
                let code = s("code");
                let (short, full) = state::error_notice(&code, &s("message"));
                if code == "insert" || code == "bad_event" {
                    if self.insert_pending {
                        self.m.answer_note = "Insert did not run".into();
                    }
                    self.insert_pending = false;
                }
                self.overlay.show_error(&short, now);
                self.m.answer = Some(Answer { text: full, problem: true });
                self.m.answer_note.clear();
            }
            _ => {}
        }
    }

    fn report(&self) -> String {
        let s = &self.m.settings;
        let mut out = vec![
            format!("Freefall for Windows (Machdock {}), Freefall {}", env!("CARGO_PKG_VERSION"), self.m.version),
            format!("Windows: {}", std::env::var("OS").unwrap_or_default()),
            format!("Mode: {}", s.effective_mode().wire()),
            format!("Model: {}", s.spec()),
            format!("Key saved: {}", self.m.provider().key_account.map(|a| self.m.key_saved(a)).unwrap_or(true)),
            format!("Microphone: {}", if self.m.mic_ok { "yes" } else { "no" }),
            format!("Brain: {:?}", self.m.status),
        ];
        if let Some(t) = self.m.tasks.first() {
            out.push(format!("Last task: {} ({} steps)", t.state, t.steps.len()));
        }
        let log = bc::log_tail(&bc::log_path(&self.m.dir), 200);
        let errs: Vec<&str> = log.lines().filter(|l| l.contains("ERROR") || l.contains("Error") || l.contains("Traceback")).collect();
        if !errs.is_empty() {
            out.push("Brain log errors:".into());
            out.extend(errs.iter().rev().take(12).rev().map(|l| l.to_string()));
        }
        out.join("\n")
    }

    fn shutdown(&mut self) {
        self.m.save_settings();
        state::save_history(&self.m.tasks, &self.m.session);
        self.close_mic();
        self.client = None;
        self.tray.remove();
        self.overlay.hide_all();
        win::kill_timer(TIMER_FRAME);
        unregister_hotkeys();
        win::quit();
    }
}

enum WinAct {
    Settings(settings::Act),
    History(history::Act),
    Onboarding(onboarding::Act),
    Disclosure(disclosure::Act),
}

fn bc_mode(m: Mode) -> bc::Mode {
    match m {
        Mode::DryRun => bc::Mode::DryRun,
        Mode::Background => bc::Mode::Background,
        Mode::Drive => bc::Mode::Drive,
        Mode::Guide => bc::Mode::Guide,
    }
}

fn hw_of(ev: &Ev) -> Option<Hw> {
    match *ev {
        Ev::Move(h, ..) | Ev::Down(h, ..) | Ev::Up(h, ..) | Ev::Wheel(h, _) | Ev::Leave(h) | Ev::Char(h, _) | Ev::Key(h, ..) | Ev::Activate(h, _) => Some(h),
        _ => None,
    }
}

fn feed_overlay(o: &mut Overlay, ev: &Ev) {
    o.input(|i| match *ev {
        Ev::Move(_, x, y) => i.mouse = Some((x, y)),
        Ev::Down(_, x, y, r) => {
            i.mouse = Some((x, y));
            i.held = true;
            i.pressed = true;
            i.right = r;
        }
        Ev::Up(_, x, y, r) => {
            i.mouse = Some((x, y));
            i.held = false;
            i.released = true;
            i.right = r;
        }
        Ev::Leave(_) => i.mouse = None,
        _ => {}
    });
}

fn register_hotkeys() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_SPACE};
    // SAFETY: hotkeys on our owner window.
    unsafe {
        RegisterHotKey(win::owner().h(), HK_TALK, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE as u32);
        RegisterHotKey(win::owner().h(), HK_OPEN, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE as u32);
    }
}

fn unregister_hotkeys() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
    // SAFETY: our own hotkeys.
    unsafe {
        UnregisterHotKey(win::owner().h(), HK_TALK);
        UnregisterHotKey(win::owner().h(), HK_OPEN);
    }
}

/// The installed app's icon (converted from the bundle's AppIcon) on the window and taskbar.
fn set_window_icon(hw: Hw, dir: &std::path::Path) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LR_LOADFROMFILE, LoadImageW};
    let p: Vec<u16> = dir.join("icon.ico").as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: loading icons from a file path; the handles live as long as the process.
    unsafe {
        let big = LoadImageW(std::ptr::null_mut(), p.as_ptr(), IMAGE_ICON, 256, 256, LR_LOADFROMFILE);
        let small = LoadImageW(std::ptr::null_mut(), p.as_ptr(), IMAGE_ICON, 32, 32, LR_LOADFROMFILE);
        if !big.is_null() {
            win::set_icon(hw, big as _, if small.is_null() { big as _ } else { small as _ });
        }
    }
}

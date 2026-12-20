//! Settings (app/Sources/FreefallApp/SettingsView.swift): a 700×520 window
//! with a 170 pt sidebar and grouped forms, quiet chrome (no visible title).

use super::comps::{self, Light};
use super::form::{self, Ctl, Out, Row, section};
use super::gfx::{self, R, Rgba};
use super::model::{Model, Status};
use super::state::{self, Memory, PROVIDERS, Mode};
use super::theme::{self, icon};
use super::ui::{Ui, id};
use std::collections::HashMap;

pub const W: f32 = 700.0;
pub const H: f32 = 520.0;
const SIDEBAR: f32 = 170.0;

pub const PANES: [&str; 7] = ["General", "Voice", "Models", "Safety", "Shortcuts", "Privacy", "About"];

#[derive(Default)]
pub struct View {
    pub pane: usize,
    pub fields: HashMap<&'static str, String>,
    pub key_account: usize,
    pub replacing: bool,
    pub report_note: String,
    pub memory: Option<Memory>,
}

pub enum Act {
    Close,
    Minimize,
    /// The brain must restart (model, provider, key, language).
    BrainChanged,
    Retry,
    RunOnboarding,
    CopyReport,
    ClearMemory,
    SeeFreefall(bool),
    ModeChanged,
    TestReply,
}

/// The fixed titlebar-less window with a sidebar: frame, sidebar, traffic lights.
pub fn sidebar_frame(ui: &mut Ui, w: f32, h: f32, sidebar: f32) -> R {
    let t = ui.t;
    let win = R::new(0.0, 0.0, w, h);
    comps::window_frame(ui, win, comps::WINDOW_RADIUS, t.window_bg);
    // Sidebar: an inset, rounded panel (macOS 26).
    let sb = R::new(8.0, 8.0, sidebar - 8.0, h - 16.0);
    ui.c.rrect(sb, comps::WINDOW_RADIUS - 6.0, t.sidebar_bg);
    ui.c.rrect_stroke(sb, comps::WINDOW_RADIUS - 6.0, t.hairline, 0.5);
    ui.drag_area(R::new(0.0, 0.0, w, 40.0));
    sb
}

pub fn draw(ui: &mut Ui, v: &mut View, m: &mut Model, active: bool) -> Vec<Act> {
    let t = ui.t;
    let mut acts = vec![];
    let sb = sidebar_frame(ui, W, H, SIDEBAR);
    // Sidebar rows
    let colors = [Rgba::hex(0x8E8E93), t.canopy, t.sky, t.hold, Rgba::hex(0x8E8E93), t.landed, Rgba::hex(0x8E8E93)];
    let glyphs = [icon::GEAR, icon::MIC_FILL, icon::CPU, icon::SHIELD, icon::KEYBOARD, icon::LOCK, icon::INFO];
    let mut y = 44.0;
    for (i, name) in PANES.iter().enumerate() {
        let r = R::new(sb.x + 8.0, y, sb.w - 16.0, 28.0);
        let resp = ui.area(id("pane") ^ i as u64, r);
        if v.pane == i {
            ui.c.rrect(r, 8.0, t.sidebar_sel);
        } else if resp.hover {
            ui.c.rrect(r, 8.0, t.sidebar_sel.a(0.4));
        }
        comps::icon_tile(ui, r.x + 6.0, r.cy(), glyphs[i], colors[i]);
        ui.c.text_left(name, r.x + 6.0 + 20.0 + 8.0, r.cy(), theme::BODY, t.ink);
        if resp.clicked {
            v.pane = i;
            v.replacing = false;
            if i == 5 {
                v.memory = Some(Memory::load());
            }
        }
        y += 30.0;
    }
    // Detail
    let dx = SIDEBAR;
    ui.c.text(PANES[v.pane], dx + 20.0, 14.0, theme::TITLE, t.ink, None);
    let area = R::new(dx, 14.0 + theme::TITLE.line_h() + 4.0, W - dx, H - (14.0 + theme::TITLE.line_h() + 4.0) - 6.0);
    let sections = sections(v, m);
    let outs = form::draw(ui, area, PANES[v.pane], &sections, &mut v.fields);
    for (key, o) in outs {
        apply(key, o, v, m, &mut acts);
    }
    comps::window_rim(ui, R::new(0.0, 0.0, W, H), comps::WINDOW_RADIUS);
    match comps::traffic_lights(ui, 22.0, 22.0, active, false) {
        Some(Light::Close) => acts.push(Act::Close),
        Some(Light::Minimize) => acts.push(Act::Minimize),
        None => {}
    }
    if ui.input.keys.contains(&0x1B) && ui.st.focus.is_none() {
        acts.push(Act::Close);
    }
    acts
}

fn status_of(m: &Model, t: &theme::Theme) -> (String, Rgba) {
    match m.status {
        Status::Ready => ("Connected".into(), t.landed),
        Status::Connecting => ("Connecting".into(), t.hold),
        Status::Unreachable => ("Not reachable".into(), t.cutaway),
        Status::Off => ("Not connected".into(), t.ink3),
    }
}

const TOLERANCE: [(&str, &str); 3] = [
    ("Sensitive", "The smallest pointer move stops a task."),
    ("Standard", "A short pointer move stops a task."),
    ("Assistive", "For gamepad, head and other assistive pointers: drift is ignored, a deliberate move still stops a task."),
];

const LANGUAGES: [&str; 10] = ["Automatic", "English", "Deutsch", "Français", "Español", "Italiano", "Português", "Nederlands", "日本語", "中文"];

fn key_accounts() -> Vec<&'static str> {
    PROVIDERS.iter().filter_map(|p| p.key_account).collect()
}

fn sections(v: &mut View, m: &Model) -> Vec<form::Section> {
    let s = &m.settings;
    let t = theme::Theme::new(m.dark);
    let yes = |b: bool| Ctl::Switch(b);
    match v.pane {
        0 => {
            let mut out = vec![
                section(
                    "Behaviour",
                    vec![
                        Row::new("mode", "Input mode", Ctl::ModeSegments(s.mode, s.drive_consent)),
                        Row::new("speed", "Speed", Ctl::Slider(s.speed, 3, "Careful", "Fast")).sub("Careful waits for the screen to settle after every step."),
                        Row::new("buddy", "Show the buddy", yes(s.show_buddy)),
                        Row::new("follow", "Follow my cursor when idle", yes(s.follow_cursor)),
                    ],
                ),
                section(
                    "Drawing on screen",
                    vec![
                        Row::new("drawing", "Let Freefall draw on my screen", yes(s.drawing_on)).sub("Boxes, arrows, numbered steps, notes and written answers. Esc clears them; click one to dismiss it."),
                        Row::new("drawvis", "Let the model see its drawings", yes(s.drawings_visible)).sub("On: the drawings are in the screenshots, so the model can check where it drew. Private mode never includes them."),
                        Row::new("cursorspeed", "Pointer speed", Ctl::Segments(vec!["Slow".into(), "Normal".into(), "Fast".into()], s.cursor_speed as usize, 210.0)),
                    ],
                ),
                section(
                    "Startup",
                    vec![
                        Row::new("login", "Open Freefall at login", yes(s.open_at_login)),
                        Row::new("updates", "Check for updates once a day", yes(s.update_daily)).sub("Asks GitHub for a newer signed release and only tells you; nothing downloads without your OK. Off: Freefall checks only when you pick Check for Updates in the tray icon's right-click menu."),
                    ],
                ),
            ];
            out.push(safety(m));
            out.push(brain(m, &t));
            out.push(section("Setup", vec![Row::new("onboarding", "Onboarding", Ctl::Button("Run onboarding again".into()))]));
            out
        }
        1 => vec![
            section(
                "Voice",
                vec![
                    Row::new("mic", "Microphone", Ctl::Popup("System default".into(), vec!["System default".into()], 200.0)),
                    Row::new("", "Format", Ctl::Mono("24 kHz mono, 40 ms chunks".into())),
                    Row::note("The microphone opens while you hold the talk keys, and stays open while Live is on. A chosen microphone that is unplugged falls back to the system default."),
                ],
            ),
            section(
                "Speech to text",
                vec![
                    Row::new("voicelocal", "Voice stays on this PC", yes(s.voice_local)).sub("Your speech is turned into text by a Whisper server on this PC (http://127.0.0.1:8178), never sent to a cloud service. The text of your request still goes to the model you picked. Live mode stays off while this is on, because it streams your voice to its model."),
                    Row::new("lang", "Language", Ctl::Popup(s.voice_language.clone(), LANGUAGES.iter().map(|l| l.to_string()).collect(), 160.0)),
                    Row::note("The language you speak. It goes to speech to text and tells the model how to read your request. Applies to the brain Freefall starts."),
                ],
            ),
            section(
                "Spoken replies",
                vec![
                    Row::new("speak", "Speak replies", yes(s.reply_voice)).sub("Off by default. Answers are always written on screen; this reads them out loud too."),
                    Row::new("engine", "Voice engine", Ctl::Popup("On this PC".into(), vec!["On this PC".into()], 160.0)).enabled(s.reply_voice),
                    Row::new("voicename", "Voice", Ctl::Popup("Default".into(), vec!["Default".into()], 160.0)).enabled(s.reply_voice),
                    Row::new("rate", "", Ctl::Slider(s.reply_rate, 0, "Slow", "Fast")).enabled(s.reply_voice),
                    Row::new("test", "Test", Ctl::Button("Play a test reply".into())).enabled(s.reply_voice),
                    Row::note("Spoken on this PC: no key, nothing leaves your computer. The talk keys or Esc stop it at once."),
                ],
            ),
        ],
        2 => {
            let accounts = key_accounts();
            let acct = accounts.get(v.key_account).copied().unwrap_or("OPENAI_API_KEY");
            let mut rows = vec![Row::new("keyacct", "Key", Ctl::Popup(acct.into(), accounts.iter().map(|a| a.to_string()).collect(), 220.0))];
            if m.key_saved(acct) && !v.replacing {
                rows.push(Row::new("replace", "Saved in Credential Manager", Ctl::Button("Replace".into())));
            } else {
                rows.push(Row::new("savekey", "", Ctl::FieldButton("key", "Paste the key", true, "Save".into())));
            }
            if m.key_error {
                rows.push(Row::note_color("Could not save to Credential Manager. Try again.", t.cutaway));
            }
            rows.push(Row::note("Keys stay in your Windows Credential Manager. Freefall hands the selected model's key (and the OpenAI key, for voice) only to the brain it starts on this PC, as that process's environment: never over the network, never to files or logs. Saving a key or changing the model restarts that brain. A brain you start yourself, or a remote one, uses its own environment."));
            vec![brain(m, &t), section("API keys", rows)]
        }
        3 => vec![safety(m)],
        4 => vec![section(
            "Keys",
            vec![
                Row::new("", "Push to talk (hold)", Ctl::Keycaps(vec!["Ctrl Space".into()])),
                Row::new("", "Open the command box", Ctl::Keycaps(vec!["Ctrl Alt Space".into()])),
                Row::new("", "Stop everything", Ctl::Keycaps(vec!["Esc Esc".into()])),
                Row::new("", "Also stop with", Ctl::Value("None".into())),
                Row::new("", "Confirm / cancel", Ctl::Keycaps(vec!["Return".into(), "Esc".into()])),
                Row::note("Esc twice always stops everything and cannot be changed. Shortcuts Windows already uses (Start, Search, screenshots, app switching and others) are refused."),
            ],
        )],
        5 => {
            let mut what = vec![Row::new("share", "Share", Ctl::Popup(if s.capture_app { "Private mode: one app" } else { "Whole screen" }.into(), vec!["Whole screen".into(), "Private mode: one app".into()], 200.0))];
            if s.capture_app {
                let cur = if s.private_app.is_empty() { "Pick an app".to_string() } else { s.private_app.clone() };
                let mut apps = vec!["Pick an app".to_string()];
                apps.extend(running_apps(&s.private_app));
                what.push(Row::new("app", "App to share", Ctl::Popup(cur, apps, 200.0)));
            }
            what.push(Row::note(format!("{}.", m.sending_text())));
            what.push(Row::note(if !s.capture_app {
                "Every window on the display you are using streams to the model while Freefall runs, plus your voice and the text of the app you are using."
            } else {
                "Only that app's windows are sent; everything else is blacked out, and Freefall reads and acts in that app only."
            }));
            if s.memory_enabled {
                what.push(Row::note(if m.recipients().is_empty() {
                    "Memory is on: your recent tasks and stated preferences stay on this PC in ~/.freefall."
                } else {
                    "Memory is on: your requests also carry a short list of your recent tasks and stated preferences, kept only on this PC in ~/.freefall."
                }));
            }
            let mem = v.memory.get_or_insert_with(Memory::load);
            let mut mem_rows = vec![Row::new("memory", "Remember my recent tasks and preferences", yes(s.memory_enabled)).sub(
                "Kept only on this PC in ~/.freefall/memory.json (readable by you alone). A short summary goes to the model you picked with each request, so it plans with your context. Nothing else leaves the PC.",
            )];
            let empty = mem.tasks.is_empty() && mem.preferences.is_empty();
            if empty {
                mem_rows.push(Row::note_color("Nothing remembered yet.", t.ink3));
            } else {
                for p in &mem.preferences {
                    mem_rows.push(Row::new("", "Preference", Ctl::Value(gfx::ellipsize(&p.text, theme::CALLOUT, 300.0))));
                }
                for e in &mem.tasks {
                    mem_rows.push(Row::new("", "Task", Ctl::Value(comps::middle_truncate(&e.text, theme::CALLOUT, 300.0))));
                }
            }
            mem_rows.push(Row::new("clearmem", "", Ctl::Button("Clear memory".into())).enabled(!empty));
            vec![
                section("What leaves your PC", what),
                section(
                    "What the model sees",
                    vec![
                        Row::new("seeff", "Let the model see Freefall", yes(s.see_freefall)),
                        Row::note("Off: the buddy, pills and popover are hidden from screen capture."),
                    ],
                ),
                section("Memory", mem_rows),
                section(
                    "Notes for one app",
                    vec![
                        Row::note("Instructions the model follows in one app only, such as how to sign emails in your mail app. An app's notes are sent only with requests while that app is the one Freefall works in or the one in front, never for other apps. They never turn confirmations off."),
                        Row::note_color("The brain on this PC keeps app notes in its own config; this window does not edit them yet.", t.ink3),
                    ],
                ),
                section(
                    "Permissions",
                    vec![
                        Row::new("perm-screen", "Screen capture", Ctl::Check(true, "Open".into())),
                        Row::new("perm-input", "Mouse and keyboard", Ctl::Check(true, "Open".into())),
                        Row::new("perm-mic", "Microphone", Ctl::Check(m.mic_ok, "Open".into())),
                    ],
                ),
            ]
        }
        _ => {
            let note = if v.report_note.is_empty() { "Copy a report".to_string() } else { "Copy a report".to_string() };
            let mut rows = vec![Row::new("report", "", Ctl::Button(note))];
            if !v.report_note.is_empty() {
                rows.push(Row::note(v.report_note.clone()));
            }
            rows.push(Row::note("Copies the app and Windows versions, mode, model name, which permissions are on, whether a key is saved, the last task's state, and error lines from the brain logs, for a GitHub issue. No keys, no request text and nothing seen on screen."));
            vec![
                section("", vec![Row::new("", "", Ctl::About("Freefall".into(), format!("Version {}. Open source, model-agnostic.", m.version)))]),
                section("Something not working?", rows),
            ]
        }
    }
}

fn safety(m: &Model) -> form::Section {
    let s = &m.settings;
    let tol = s.pointer_tolerance.min(2) as usize;
    let mut tr = Row::new("tolerance", "Pointer tolerance", Ctl::Segments(TOLERANCE.iter().map(|t| t.0.to_string()).collect(), tol, 260.0));
    tr = tr.sub(format!("{} Used in Drive and Dry-run.", TOLERANCE[tol].1));
    section(
        "Safety",
        vec![
            Row::new("risky", "Ask before sending, deleting, paying or entering a password", Ctl::Switch(s.confirm_risky)).sub("Off: Freefall asks only before quitting an app or closing a window or tab."),
            Row::new("countdown", "Countdown", Ctl::Stepper(format!("{} s", s.countdown))).sub("How long a confirmation waits. If you don't choose Now, Freefall does not do it."),
            Row::new("drive", "Allow Drive mode", Ctl::Switch(s.drive_consent)).sub("Drive uses your real mouse and keyboard. Press Esc twice to stop."),
            Row::new("", "Stop", Ctl::Value("Esc twice, always on".into())),
            tr,
        ],
    )
}

fn brain(m: &Model, t: &theme::Theme) -> form::Section {
    let s = &m.settings;
    let (st, c) = status_of(m, t);
    let mut rows = vec![Row::new("", "Brain", Ctl::Status(st, c))];
    if m.status == Status::Unreachable {
        rows.push(Row::new("retry", "", Ctl::Button("Retry".into())));
    }
    if let Some(n) = &m.note {
        rows.push(Row::note(n.clone()));
    }
    rows.push(Row::new("autostart", "Start the brain automatically", Ctl::Switch(s.auto_start_brain)).sub("When nothing answers at a local brain URL, Freefall starts one with your model and keys."));
    rows.push(Row::new("provider", "Provider", Ctl::Popup(m.provider().name.into(), PROVIDERS.iter().map(|p| p.name.to_string()).collect(), 130.0)));
    rows.push(Row::new("model", "Model", Ctl::Field("model", 200.0, false, "", true)));
    if m.provider().scripted() {
        rows.push(Row::note(state::DEMO_NOTICE));
    } else {
        rows.push(Row::note(m.provider().key_hint));
    }
    section("Brain", rows)
}

/// Visible top-level apps (process names) for Private mode.
fn running_apps(saved: &str) -> Vec<String> {
    let mut v = super::sys::window_apps();
    if !saved.is_empty() && !v.iter().any(|a| a == saved) {
        v.insert(0, saved.to_string());
    }
    v
}

fn apply(key: &str, o: Out, v: &mut View, m: &mut Model, acts: &mut Vec<Act>) {
    let s = &mut m.settings;
    match (key, o) {
        ("mode", Out::Mode(md)) => {
            s.mode = md;
            acts.push(Act::ModeChanged);
        }
        ("speed", Out::Slid(x)) => s.speed = x,
        ("buddy", Out::Toggled(b)) => s.show_buddy = b,
        ("follow", Out::Toggled(b)) => s.follow_cursor = b,
        ("drawing", Out::Toggled(b)) => s.drawing_on = b,
        ("drawvis", Out::Toggled(b)) => s.drawings_visible = b,
        ("cursorspeed", Out::Picked(i)) => s.cursor_speed = i as u8,
        ("login", Out::Toggled(b)) => {
            s.open_at_login = b;
            super::sys::set_run_at_login(b, &m.dir);
        }
        ("updates", Out::Toggled(b)) => s.update_daily = b,
        ("onboarding", Out::Clicked(_)) => acts.push(Act::RunOnboarding),
        ("risky", Out::Toggled(b)) => {
            s.confirm_risky = b;
            acts.push(Act::BrainChanged);
        }
        ("countdown", Out::Step(d)) => s.countdown = (s.countdown as i32 + d).clamp(1, 10) as u32,
        ("drive", Out::Toggled(b)) => {
            s.drive_consent = b;
            if !b && s.mode == Mode::Drive {
                s.mode = Mode::Background;
            }
            acts.push(Act::ModeChanged);
        }
        ("tolerance", Out::Picked(i)) => s.pointer_tolerance = i as u8,
        ("retry", Out::Clicked(_)) => acts.push(Act::Retry),
        ("autostart", Out::Toggled(b)) => s.auto_start_brain = b,
        ("provider", Out::Picked(i)) => {
            if let Some(p) = PROVIDERS.get(i) {
                s.provider = p.name.into();
                s.model = p.default_model.into();
                v.fields.insert("model", s.model.clone());
                acts.push(Act::BrainChanged);
            }
        }
        ("model", Out::Submitted) => {
            s.model = v.fields.get("model").cloned().unwrap_or_default().trim().to_string();
            acts.push(Act::BrainChanged);
        }
        ("voicelocal", Out::Toggled(b)) => s.voice_local = b,
        ("lang", Out::Picked(i)) => {
            s.voice_language = LANGUAGES[i.min(LANGUAGES.len() - 1)].into();
            acts.push(Act::BrainChanged);
        }
        ("speak", Out::Toggled(b)) => s.reply_voice = b,
        ("rate", Out::Slid(x)) => s.reply_rate = x,
        ("test", Out::Clicked(_)) => acts.push(Act::TestReply),
        ("keyacct", Out::Picked(i)) => {
            v.key_account = i;
            v.replacing = false;
            v.fields.remove("key");
            m.key_error = false;
        }
        ("replace", Out::Clicked(_)) => v.replacing = true,
        ("savekey", Out::Submitted) => {
            let accounts = key_accounts();
            let acct = accounts.get(v.key_account).copied().unwrap_or("OPENAI_API_KEY");
            let key = v.fields.get("key").cloned().unwrap_or_default();
            let ok = crate::brainclient::keys::save(&m.app_id, acct, key.trim());
            m.key_error = !ok;
            if let Some(f) = v.fields.get_mut("key") {
                // Overwrite the draft before dropping it.
                let n = f.len();
                f.clear();
                f.push_str(&"\0".repeat(n));
                f.clear();
            }
            if ok {
                v.replacing = false;
                acts.push(Act::BrainChanged);
            }
        }
        ("share", Out::Picked(i)) => {
            s.capture_app = i == 1;
            acts.push(Act::BrainChanged);
        }
        ("app", Out::Picked(i)) => {
            let apps = running_apps(&s.private_app);
            s.private_app = if i == 0 { String::new() } else { apps.get(i - 1).cloned().unwrap_or_default() };
            acts.push(Act::BrainChanged);
        }
        ("seeff", Out::Toggled(b)) => {
            s.see_freefall = b;
            acts.push(Act::SeeFreefall(b));
        }
        ("memory", Out::Toggled(b)) => s.memory_enabled = b,
        ("clearmem", Out::Clicked(_)) => {
            acts.push(Act::ClearMemory);
            v.memory = Some(Memory::default());
        }
        ("perm-screen" | "perm-input", Out::Clicked(_)) => super::sys::open_uri("ms-settings:privacy"),
        ("perm-mic", Out::Clicked(_)) => super::sys::open_uri("ms-settings:privacy-microphone"),
        ("report", Out::Clicked(_)) => acts.push(Act::CopyReport),
        _ => {}
    }
}

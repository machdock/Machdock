//! The app's model, ported from app/Sources/FreefallApp/AppState.swift and
//! FreefallCore (BrainLaunch, Disclosure, CompanionNotice, MemoryStore):
//! settings, tasks and history, plain-words helpers.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Providers (BrainLaunch.providers), mapped to the brain's vendors
// ---------------------------------------------------------------------------

pub struct Provider {
    pub name: &'static str,
    pub vendor: &'static str,
    pub key_account: Option<&'static str>,
    pub default_model: &'static str,
    pub key_hint: &'static str,
}

impl Provider {
    pub fn scripted(&self) -> bool {
        self.vendor == "fake"
    }
}

/// The original also lists "ChatGPT plan" (the Codex CLI); there is no Codex
/// sign-in to reuse on Windows, so it is left out here.
pub const PROVIDERS: &[Provider] = &[
    Provider { name: "OpenRouter", vendor: "openrouter", key_account: Some("OPENROUTER_API_KEY"), default_model: "anthropic/claude-haiku-5.5", key_hint: "One key for many models: openrouter.ai/keys" },
    Provider { name: "OpenAI", vendor: "openai", key_account: Some("OPENAI_API_KEY"), default_model: "gpt-6-luna", key_hint: "platform.openai.com/api-keys" },
    Provider { name: "Anthropic", vendor: "anthropic", key_account: Some("ANTHROPIC_API_KEY"), default_model: "claude-haiku-5-5", key_hint: "console.anthropic.com/settings/keys" },
    Provider { name: "Gemini", vendor: "gemini", key_account: Some("GEMINI_API_KEY"), default_model: "gemini-3.1-flash-lite", key_hint: "aistudio.google.com/apikey" },
    Provider { name: "DeepSeek", vendor: "deepseek", key_account: Some("DEEPSEEK_API_KEY"), default_model: "deepseek-flash", key_hint: "platform.deepseek.com/api_keys" },
    Provider { name: "Local", vendor: "ollama", key_account: None, default_model: "qwen3-vl:4b-instruct", key_hint: "Runs on this PC with Ollama, no key needed" },
    Provider { name: "Demo", vendor: "fake", key_account: None, default_model: "demo", key_hint: "A scripted model for a first look: no key, no network" },
];

pub fn provider(name: &str) -> &'static Provider {
    PROVIDERS.iter().find(|p| p.name.eq_ignore_ascii_case(name)).unwrap_or(&PROVIDERS[0])
}

pub fn company(vendor: &str) -> Option<&'static str> {
    Some(match vendor {
        "openrouter" => "OpenRouter",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Google",
        "deepseek" => "DeepSeek",
        _ => return None,
    })
}

pub fn model_company(model: &str) -> Option<&'static str> {
    let org = model.split('/').next()?.to_ascii_lowercase();
    if !model.contains('/') {
        return None;
    }
    Some(match org.as_str() {
        "google" => "Google",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "meta-llama" | "meta" => "Meta",
        "mistralai" | "mistral" => "Mistral",
        "qwen" => "Alibaba Cloud",
        "x-ai" | "xai" => "xAI",
        "deepseek" => "DeepSeek",
        "moonshotai" => "Moonshot AI",
        "z-ai" => "Zhipu AI",
        "amazon" => "Amazon",
        "microsoft" => "Microsoft",
        "cohere" => "Cohere",
        _ => return None,
    })
}

/// "OpenRouter (Google model)" etc. (Disclosure.plannerName)
pub fn planner_name(provider_name: &str, model: &str) -> Option<String> {
    let p = provider(provider_name);
    let c = company(p.vendor)?;
    match model_company(model) {
        Some(r) if r != c => Some(format!("{c} ({r} model)")),
        _ => Some(c.to_string()),
    }
}

pub fn list(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

// ---------------------------------------------------------------------------
// Modes
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    DryRun,
    Background,
    Drive,
    Guide,
}

impl Mode {
    pub fn wire(self) -> &'static str {
        match self {
            Mode::DryRun => "dry-run",
            Mode::Background => "background",
            Mode::Drive => "drive",
            Mode::Guide => "guide",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Mode::DryRun => "Dry-run",
            Mode::Background => "Background",
            Mode::Drive => "Drive",
            Mode::Guide => "Guide",
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Mode::DryRun => "Shows what it would do. Nothing is clicked.",
            Mode::Background => "Acts in your apps while you keep working. Your pointer stays put.",
            Mode::Drive => "Uses your real mouse and keyboard. Move to take over.",
            Mode::Guide => "Explains, points and draws. You do the clicking; it never acts.",
        }
    }
}

/// BrainLaunch.effectiveMode: Demo is always a dry run (or Guide), Drive needs consent.
pub fn effective_mode(requested: Mode, provider_name: &str, drive_consent: bool) -> Mode {
    if provider(provider_name).scripted() {
        return if requested == Mode::Guide { Mode::Guide } else { Mode::DryRun };
    }
    if requested == Mode::Drive && !drive_consent {
        return Mode::Background;
    }
    requested
}

// ---------------------------------------------------------------------------
// Settings (UserDefaults in the original; JSON next to the app here)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub provider: String,
    pub model: String,
    pub mode: Mode,
    pub drive_consent: bool,
    pub confirm_risky: bool,
    pub countdown: u32,
    pub show_buddy: bool,
    pub follow_cursor: bool,
    pub speed: f32,
    pub see_freefall: bool,
    pub drawing_on: bool,
    pub drawings_visible: bool,
    pub cursor_speed: u8,
    pub onboarded: bool,
    pub capture_app: bool,
    pub private_app: String,
    pub consent: Option<Vec<String>>,
    pub auto_start_brain: bool,
    pub update_daily: bool,
    pub voice_local: bool,
    pub voice_language: String,
    pub pointer_tolerance: u8,
    pub live_voice: bool,
    pub memory_enabled: bool,
    pub open_at_login: bool,
    pub remember_tasks: bool,
    pub live_provider: String,
    pub app_notes: String,
    pub reply_voice: bool,
    pub reply_rate: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: "OpenRouter".into(),
            model: String::new(),
            mode: Mode::Background,
            drive_consent: false,
            confirm_risky: true,
            countdown: 3,
            show_buddy: true,
            follow_cursor: true,
            speed: 0.5,
            see_freefall: false,
            drawing_on: true,
            drawings_visible: false,
            cursor_speed: 1,
            onboarded: false,
            capture_app: false,
            private_app: String::new(),
            consent: None,
            auto_start_brain: true,
            update_daily: false,
            voice_local: false,
            voice_language: "Automatic".into(),
            pointer_tolerance: 1,
            live_voice: true,
            memory_enabled: true,
            open_at_login: false,
            remember_tasks: true,
            live_provider: "OpenAI Realtime".into(),
            app_notes: String::new(),
            reply_voice: false,
            reply_rate: 0.5,
        }
    }
}

impl Settings {
    pub fn path(dir: &std::path::Path) -> PathBuf {
        dir.join("freefall-settings.json")
    }
    pub fn load(dir: &std::path::Path) -> Settings {
        let mut s: Settings = std::fs::read_to_string(Self::path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        s.countdown = s.countdown.clamp(1, 10);
        if s.model.trim().is_empty() {
            s.model = provider(&s.provider).default_model.to_string();
        }
        s
    }
    pub fn save(&self, dir: &std::path::Path) {
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(dir), t);
        }
    }
    pub fn effective_mode(&self) -> Mode {
        effective_mode(self.mode, &self.provider, self.drive_consent)
    }
    pub fn spec(&self) -> String {
        let p = provider(&self.provider);
        let m = self.model.trim();
        format!("{}:{}", p.vendor, if m.is_empty() { p.default_model } else { m })
    }
    pub fn disclosure_accepted(&self) -> bool {
        self.consent.is_some()
    }
}

// ---------------------------------------------------------------------------
// Disclosure texts
// ---------------------------------------------------------------------------

/// Who receives data (Disclosure.recipients), for this client's settings.
pub fn recipients(s: &Settings, openai_key: bool, live: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |n: Option<String>| {
        if let Some(n) = n
            && !out.contains(&n)
        {
            out.push(n);
        }
    };
    add(planner_name(&s.provider, &s.model));
    if live {
        add(Some(if s.live_provider.starts_with("Gemini") { "Google" } else { "OpenAI" }.to_string()));
    }
    if openai_key {
        add(Some("OpenAI".into()));
    }
    out
}

/// Disclosure.firstRun with "Mac" read as this PC.
pub fn first_run_text(recipients: &[String], voice_local: bool, memory_on: bool) -> String {
    const MEMORY_SENT: &str = "Memory is on: your requests also carry a short list of your recent tasks and stated preferences, kept only on this PC in ~/.freefall.";
    const MEMORY_LOCAL: &str = "Memory is on: your recent tasks and stated preferences stay on this PC in ~/.freefall.";
    if recipients.is_empty() {
        let base = "Freefall reads your screen, your voice and the text of the app you are using on this PC only, while it is running.";
        return if memory_on { format!("{base} {MEMORY_LOCAL}") } else { base.to_string() };
    }
    let base = if voice_local {
        format!("Freefall sends your screen and the text of the app you are using to {}, while it is running. Your voice stays on this PC.", list(recipients))
    } else {
        format!("Freefall sends your screen, your voice and the text of the app you are using to {}, while it is running.", list(recipients))
    };
    if memory_on { format!("{base} {MEMORY_SENT}") } else { base }
}

pub const PRIVATE_MODE_HINT: &str = "Private mode sends only the windows of one app you pick.";

/// Disclosure.indicator.
pub fn indicator(app: bool, target: &str, recipients: &[String], active: bool, voice_local: bool) -> String {
    let stays = if voice_local { "; your voice stays on this PC" } else { "" };
    if !app {
        if recipients.is_empty() {
            return "Your screen, voice and app text stay on this PC".into();
        }
        if voice_local {
            return if active {
                format!("Sending your screen and app text to {}{stays}", list(recipients))
            } else {
                format!("Shared with {} when you ask: your screen and app text{stays}", list(recipients))
            };
        }
        return if active {
            format!("Sending your screen, voice and app text to {}", list(recipients))
        } else {
            format!("Shared with {} when you ask: your screen, voice and app text", list(recipients))
        };
    }
    if target.is_empty() {
        return "Private mode: pick an app to share in Settings".into();
    }
    if recipients.is_empty() {
        return format!("Private: only {target}, and it stays on this PC");
    }
    if active {
        format!("Private: sending only {target} to {}{stays}", list(recipients))
    } else {
        format!("Private: {target} only, shared with {} when you ask{stays}", list(recipients))
    }
}

/// Disclosure.menuBarTitle (the tray tooltip's first line here).
pub fn menu_bar_title(app: bool, target: &str, recipients: &[String], active: bool) -> String {
    if app && target.is_empty() {
        return "Private: no app picked".into();
    }
    if recipients.is_empty() {
        return "Stays on this PC".into();
    }
    if !active {
        return format!("Shared with {} when you ask", list(recipients));
    }
    format!("{} → {}", if app { target } else { "Screen" }, recipients.join(", "))
}

pub const DEMO_NOTICE: &str = "This is the Demo model. It is a scripted demo: it shows a plan and where it would act, but it never clicks or types. Pick a real model to get work done.";

pub struct Offer {
    pub provider: Option<&'static str>,
    pub title: String,
    pub note: String,
}

/// ModelChoice.offer without the ChatGPT plan branch.
pub fn model_offer(provider_name: &str, key_saved: impl Fn(&str) -> bool) -> Option<Offer> {
    let p = provider(provider_name);
    let needs = if p.scripted() { true } else { p.key_account.map(|a| !key_saved(a)).unwrap_or(false) };
    if !needs {
        return None;
    }
    let why = if p.scripted() { DEMO_NOTICE.to_string() } else { format!("{} needs a key before it can work.", p.name) };
    if let Some(ready) = PROVIDERS.iter().find(|q| q.key_account.map(&key_saved).unwrap_or(false)) {
        return Some(Offer { provider: Some(ready.name), title: format!("Use {}", ready.name), note: format!("{why} Your {} key is already saved.", ready.name) });
    }
    Some(Offer {
        provider: None,
        title: "Pick a real model".into(),
        note: if p.scripted() { why } else { format!("{why} Paste it in Settings > Models, or pick another model.") },
    })
}

// ---------------------------------------------------------------------------
// Companion notice (CompanionNotice.swift)
// ---------------------------------------------------------------------------

pub const NOTICE_LIMIT: usize = 40;

/// One line within `limit` characters: whole words, then "…".
pub fn fit(text: &str, limit: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= limit {
        return one;
    }
    let mut out = String::new();
    for word in one.split(' ') {
        let next = if out.is_empty() { word.to_string() } else { format!("{out} {word}") };
        if next.chars().count() > limit - 1 {
            break;
        }
        out = next;
    }
    if out.is_empty() {
        out = one.chars().take(limit - 1).collect();
    }
    while out.ends_with([',', ';', ':', '-']) {
        out.pop();
    }
    out + "…"
}

/// (short, full) for a brain `error` event.
pub fn error_notice(code: &str, message: &str) -> (String, String) {
    let msg = message.trim();
    if !msg.is_empty() && msg.chars().count() <= NOTICE_LIMIT {
        return (msg.to_string(), msg.to_string());
    }
    let lower = msg.to_lowercase();
    let short = match code {
        "timeout" => "Took too long, so I stopped",
        "stuck" => "Stuck on the same step, so I stopped",
        "max_turns" => "Ran out of steps before finishing",
        "unverified" => "Done, but I could not confirm it",
        "instant" => "That command did not run",
        "insert" => "Insert did not run",
        "agent_acting" => "Another agent is acting",
        "acting_lock" => "Cannot create the acting lock",
        "audio" | "audio_busy" | "audio_empty" => "I could not hear that",
        "capture_start" => "Screen capture stopped",
        _ => {
            if lower.contains("401") || lower.contains("403") || lower.contains("api key") || lower.contains("unauthorized") {
                "The model refused the key"
            } else if lower.contains("429") || lower.contains("quota") || lower.contains("rate limit") {
                "The model is busy or out of quota"
            } else if lower.contains("timed out") || lower.contains("timeout") {
                "The model took too long"
            } else if lower.contains("connect") || lower.contains("network") || lower.contains("offline") {
                "Could not reach the model"
            } else {
                "That did not work"
            }
        }
    };
    (fit(short, NOTICE_LIMIT), if msg.is_empty() { short.to_string() } else { msg.to_string() })
}

// ---------------------------------------------------------------------------
// Buddy state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuddyState {
    Idle,
    Listening,
    Thinking,
    Working,
    Waiting,
    Paused,
    Error,
    Done,
}

impl BuddyState {
    pub fn from_label(l: &str) -> BuddyState {
        match l {
            "Listening" => BuddyState::Listening,
            "Thinking" => BuddyState::Thinking,
            "Working" => BuddyState::Working,
            "Paused" => BuddyState::Paused,
            "Waiting for you" => BuddyState::Waiting,
            _ => BuddyState::Idle,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            BuddyState::Idle => "",
            BuddyState::Listening => "Listening",
            BuddyState::Thinking => "Thinking",
            BuddyState::Working => "Working",
            BuddyState::Waiting => "Waiting for you",
            BuddyState::Paused => "Paused",
            BuddyState::Error => "Error",
            BuddyState::Done => "Done",
        }
    }
}

// ---------------------------------------------------------------------------
// Tasks and history
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Done,
    Active,
    Waiting,
    Todo,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub id: String,
    pub line: String,
    pub text: String,
    pub status: StepStatus,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub via: Option<String>,
    #[serde(default)]
    pub see: Option<f64>,
    #[serde(default)]
    pub send: Option<f64>,
    #[serde(default)]
    pub think: Option<f64>,
    #[serde(default)]
    pub act: Option<f64>,
    #[serde(default)]
    pub app: Option<f64>,
    #[serde(default)]
    pub check: Option<f64>,
    #[serde(default, rename = "waitedMs")]
    pub waited_ms: Option<f64>,
}

impl Step {
    pub fn new(id: &str, line: &str, status: StepStatus) -> Step {
        Step {
            id: id.to_string(),
            line: line.to_string(),
            text: words(line),
            status,
            ok: None,
            via: None,
            see: None,
            send: None,
            think: None,
            act: None,
            app: None,
            check: None,
            waited_ms: None,
        }
    }
    pub fn total_ms(&self) -> f64 {
        [self.see, self.send, self.think, self.act, self.app, self.check].iter().flatten().sum()
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TaskRecord {
    pub id: String,
    #[serde(default)]
    pub run: Option<String>,
    pub title: String,
    pub state: String,
    pub started: f64,
    #[serde(default)]
    pub ended: Option<f64>,
    pub mode: String,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

impl TaskRecord {
    pub fn duration(&self) -> f64 {
        self.ended.unwrap_or_else(now) - self.started
    }
    pub fn landed(&self) -> bool {
        self.state == "done"
    }
}

fn run_key(session: &str, task: &str) -> String {
    format!("{session}/{task}")
}

pub fn retaining_history(tasks: Vec<TaskRecord>, session: &str) -> Vec<TaskRecord> {
    let prefix = run_key(session, "");
    let mut kept = 0;
    tasks
        .into_iter()
        .filter(|t| {
            if (t.state == "active" || t.state == "queued") && t.run.as_deref().is_some_and(|r| r.starts_with(&prefix)) {
                return true;
            }
            kept += 1;
            kept <= 200
        })
        .collect()
}

/// TaskBook.update
pub fn task_update(tasks: &mut Vec<TaskRecord>, session: &str, mode: &str, task_id: &str, state: &str, title: &str, notes: Option<Vec<String>>) {
    let key = run_key(session, task_id);
    let t = now();
    if let Some(r) = tasks.iter_mut().find(|r| r.run.as_deref() == Some(&key)) {
        r.state = state.to_string();
        r.title = title.to_string();
        if let Some(n) = notes {
            r.notes = n;
        }
        if (state == "done" || state == "stopped" || state == "failed") && r.ended.is_none() {
            r.ended = Some(t);
            for s in r.steps.iter_mut() {
                if matches!(s.status, StepStatus::Active | StepStatus::Waiting) {
                    s.status = if state == "done" { StepStatus::Done } else { StepStatus::Failed };
                }
            }
        }
    } else {
        let ended = if state == "done" || state == "stopped" || state == "failed" { Some(t) } else { None };
        tasks.insert(
            0,
            TaskRecord {
                id: uuid(),
                run: Some(key),
                title: title.to_string(),
                state: state.to_string(),
                started: t,
                ended,
                mode: mode.to_string(),
                notes: notes.unwrap_or_default(),
                steps: Vec::new(),
            },
        );
    }
    let all = std::mem::take(tasks);
    *tasks = retaining_history(all, session);
}

pub fn active_index(tasks: &[TaskRecord], session: &str) -> Option<usize> {
    let prefix = run_key(session, "");
    tasks.iter().position(|t| t.state == "active" && t.run.as_deref().is_some_and(|r| r.starts_with(&prefix)))
}

/// TaskBook.record
pub fn record_step(tasks: &mut [TaskRecord], session: &str, step: Step) {
    let Some(i) = active_index(tasks, session) else { return };
    if let Some(j) = tasks[i].steps.iter().position(|s| s.id == step.id) {
        tasks[i].steps[j] = step;
    } else {
        tasks[i].steps.push(step);
    }
}

pub fn step_index(tasks: &[TaskRecord], session: &str, cmd: &str) -> Option<(usize, usize)> {
    let prefix = run_key(session, "");
    for (i, t) in tasks.iter().enumerate() {
        if t.run.as_deref().is_some_and(|r| r.starts_with(&prefix))
            && let Some(j) = t.steps.iter().position(|s| s.id == cmd)
        {
            return Some((i, j));
        }
    }
    None
}

fn uuid() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub fn history_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Freefall");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("history.json")
}

pub fn load_history() -> Vec<TaskRecord> {
    std::fs::read(history_path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

pub fn save_history(tasks: &[TaskRecord], session: &str) {
    let kept = retaining_history(tasks.to_vec(), session);
    if let Ok(d) = serde_json::to_vec(&kept) {
        let p = history_path();
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, d).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

// ---------------------------------------------------------------------------
// Memory (~/.freefall/memory.json, MemoryStore.swift)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MemEntry {
    pub text: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Memory {
    pub version: u32,
    pub tasks: Vec<MemEntry>,
    pub preferences: Vec<MemEntry>,
}

impl Default for Memory {
    fn default() -> Self {
        Memory { version: 1, tasks: vec![], preferences: vec![] }
    }
}

impl Memory {
    pub fn path() -> PathBuf {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        home.join(".freefall").join("memory.json")
    }
    pub fn load() -> Memory {
        std::fs::read(Self::path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, t);
        }
    }
    pub fn clear() {
        let _ = std::fs::remove_file(Self::path());
    }
    pub fn record(&mut self, task: &str) {
        let Some(t) = clean(task) else { return };
        let at = iso_now();
        self.tasks.retain(|e| !e.text.eq_ignore_ascii_case(&t));
        self.tasks.insert(0, MemEntry { text: t, at: at.clone() });
        self.tasks.truncate(12);
        if let Some(p) = stated_preference(task).and_then(|p| clean(&p)) {
            self.preferences.retain(|e| !e.text.eq_ignore_ascii_case(&p));
            self.preferences.insert(0, MemEntry { text: p, at });
            self.preferences.truncate(12);
        }
        self.save();
    }
    pub fn context(&self) -> String {
        let mut lines = vec![];
        if !self.preferences.is_empty() {
            lines.push(format!("Stated preferences: {}", self.preferences.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(" | ")));
        }
        if !self.tasks.is_empty() {
            lines.push(format!("Recent tasks (newest first): {}", self.tasks.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(" | ")));
        }
        lines.join("\n").chars().take(1500).collect()
    }
}

fn iso_now() -> String {
    let s = now() as i64;
    let (d, rem) = (s.div_euclid(86400), s.rem_euclid(86400));
    let (y, m, dd) = civil(d);
    format!("{y:04}-{m:02}-{dd:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Days since 1970-01-01 to (year, month, day).
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn stated_preference(text: &str) -> Option<String> {
    let t = text.trim();
    let lower = t.to_lowercase();
    for p in ["remember that ", "remember: ", "remember "] {
        if lower.starts_with(p) {
            return Some(t[p.len()..].to_string());
        }
    }
    for p in ["i prefer ", "i always ", "i never ", "i like ", "i use ", "call me ", "always ", "never ", "my name is "] {
        if lower.starts_with(p) {
            return Some(t.to_string());
        }
    }
    None
}

fn looks_secret(w: &str) -> bool {
    let core = w.trim_matches(|c: char| c.is_ascii_punctuation());
    if core.chars().count() < 20 {
        return false;
    }
    core.chars().all(|c| c.is_alphanumeric() || "-_./+=".contains(c)) && core.chars().any(|c| c.is_ascii_digit()) && core.chars().any(|c| c.is_alphabetic())
}

fn clean(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if ["password", "passcode", "api key", "secret", "token"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let t = text.split_whitespace().filter(|w| !looks_secret(w)).collect::<Vec<_>>().join(" ");
    if t.is_empty() { None } else { Some(t.chars().take(200).collect()) }
}

// ---------------------------------------------------------------------------
// Words and formats
// ---------------------------------------------------------------------------

/// Step.words(for:) — plain words for a command line.
pub fn words(line: &str) -> String {
    let l = line.trim();
    let mut it = l.splitn(2, char::is_whitespace);
    let verb = it.next().unwrap_or("").to_ascii_lowercase();
    let rest = it.next().unwrap_or("").trim();
    let unq = |s: &str| s.trim().trim_matches(|c| c == '"' || c == '“' || c == '”').to_string();
    let rest_no_el = |s: &str| -> String {
        let s = s.trim();
        if let Some(r) = s.strip_prefix('#') { r.split_once(char::is_whitespace).map(|x| x.1.to_string()).unwrap_or_default() } else { s.to_string() }
    };
    match verb.as_str() {
        "type" | "write" => format!("Typed \"{}\"", unq(&rest_no_el(rest))),
        "click" | "rightclick" => {
            if rest.starts_with('#') { "Pressed".into() } else { "Clicked".into() }
        }
        "double" | "doubleclick" | "dblclick" => "Double-clicked".into(),
        "press" | "key" | "hotkey" | "keypress" => {
            if rest.starts_with('#') { "Pressed".into() } else { format!("Pressed {}", rest.replace(' ', "+")) }
        }
        "scroll" => "Scrolled".into(),
        "drag" => "Dragged".into(),
        "move" | "hover" => "Moved".into(),
        "wait" | "sleep" => format!("Waited {} ms", rest.split_whitespace().next().unwrap_or("0")),
        "say" => format!("Said \"{}\"", unq(rest)),
        "done" | "finish" => {
            let t = unq(rest);
            if t.is_empty() { "Done".into() } else { t }
        }
        "inspect" => "Looked closer".into(),
        "focus" => "Focused".into(),
        "open" => format!("Opened {}", unq(rest)),
        "copy" => "Copied a picture".into(),
        "point" => {
            let label = l.find('"').map(|i| unq(&l[i..])).unwrap_or_default();
            if label.is_empty() { "Pointed".into() } else { format!("Pointed at \"{label}\"") }
        }
        "clear" => "Cleared the drawings".into(),
        "circle" | "arrow" | "highlight" | "box" | "ellipse" | "line" | "stroke" | "step" | "label" | "card" | "text" | "pen" | "marker" | "ink" => "Drew on the screen".into(),
        "erase" => "Erased a drawing".into(),
        "answer" => "Showed the answer".into(),
        _ => l.to_string(),
    }
}

/// formatDuration (Components.swift).
pub fn format_duration(s: f64) -> String {
    if s < 10.0 {
        format!("{s:.1} s")
    } else if s < 60.0 {
        format!("{s:.0} s")
    } else if s < 3600.0 {
        format!("{} min", (s / 60.0) as i64)
    } else {
        format!("{} h", (s / 3600.0) as i64)
    }
}

pub fn elapsed(s: f64) -> String {
    let s = s.max(0.0) as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Local time offset in seconds (from the Windows time zone).
pub fn local_offset() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: out-pointer to a zeroed struct.
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
        -(bias as i64) * 60
    }
}

const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

pub fn weekday(t: f64) -> &'static str {
    let d = ((t as i64 + local_offset()).div_euclid(86400)).rem_euclid(7);
    WEEKDAYS[d as usize]
}

pub fn ago(t: f64) -> String {
    let s = now() - t;
    if s < 3600.0 {
        format!("{} m", ((s / 60.0) as i64).max(1))
    } else if s < 86400.0 {
        format!("{} h", (s / 3600.0) as i64)
    } else {
        weekday(t).to_string()
    }
}

/// "14:02" in local time.
pub fn clock_time(t: f64) -> String {
    let l = t as i64 + local_offset();
    let r = l.rem_euclid(86400);
    format!("{:02}:{:02}", r / 3600, r % 3600 / 60)
}

/// "12 Dec" in local time.
pub fn short_date(t: f64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, m, d) = civil(local_day(t));
    format!("{d} {}", MONTHS[(m as usize).clamp(1, 12) - 1])
}

/// Local day index (days since epoch) of a time.
pub fn local_day(t: f64) -> i64 {
    (t as i64 + local_offset()).div_euclid(86400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_whole_words() {
        assert_eq!(fit("short", 40), "short");
        let f = fit("Freefall lost its connection to the brain and is trying again", 40);
        assert!(f.chars().count() <= 40);
        assert!(f.ends_with('…'));
        assert!(!f.contains("tryi…"));
    }

    #[test]
    fn effective_mode_rules() {
        assert_eq!(effective_mode(Mode::Drive, "Demo", true), Mode::DryRun);
        assert_eq!(effective_mode(Mode::Guide, "Demo", false), Mode::Guide);
        assert_eq!(effective_mode(Mode::Drive, "OpenAI", false), Mode::Background);
        assert_eq!(effective_mode(Mode::Drive, "OpenAI", true), Mode::Drive);
    }

    #[test]
    fn words_for_lines() {
        assert_eq!(words("click 712 116"), "Clicked");
        assert_eq!(words("type \"Jev\""), "Typed \"Jev\"");
        assert_eq!(words("press cmd+f"), "Pressed cmd+f");
        assert_eq!(words("point 10 20 \"Search\""), "Pointed at \"Search\"");
        assert_eq!(words("open \"Notes\""), "Opened Notes");
    }

    #[test]
    fn task_book_updates_and_records() {
        let mut t = vec![];
        task_update(&mut t, "s1", "dry-run", "1", "active", "Search for Jev", None);
        record_step(&mut t, "s1", Step { id: "c1".into(), line: "click 1 2".into(), text: "Clicked".into(), status: StepStatus::Done, ok: Some(true), via: None, see: Some(10.0), send: None, think: Some(5.0), act: None, app: None, check: None, waited_ms: None });
        assert_eq!(active_index(&t, "s1"), Some(0));
        assert_eq!(step_index(&t, "s1", "c1"), Some((0, 0)));
        assert_eq!(t[0].steps[0].total_ms(), 15.0);
        task_update(&mut t, "s1", "dry-run", "1", "done", "Search for Jev", None);
        assert!(t[0].ended.is_some());
        assert!(t[0].landed());
        assert_eq!(active_index(&t, "s1"), None);
    }

    #[test]
    fn disclosure_texts() {
        let r = vec!["OpenRouter (Anthropic model)".to_string()];
        assert_eq!(menu_bar_title(false, "", &r, true), "Screen → OpenRouter (Anthropic model)");
        assert_eq!(menu_bar_title(false, "", &[], true), "Stays on this PC");
        assert!(first_run_text(&r, false, false).starts_with("Freefall sends your screen, your voice"));
        assert_eq!(planner_name("OpenRouter", "anthropic/claude-haiku-5.5").as_deref(), Some("OpenRouter (Anthropic model)"));
        assert_eq!(planner_name("Demo", "demo"), None);
        assert_eq!(list(&["A".into(), "B".into(), "C".into()]), "A, B and C");
    }

    #[test]
    fn memory_rules() {
        assert_eq!(stated_preference("I prefer dark mode").as_deref(), Some("I prefer dark mode"));
        assert_eq!(stated_preference("remember that my dog is Rex").as_deref(), Some("my dog is Rex"));
        assert!(clean("my password is hunter2").is_none());
        assert_eq!(clean("use key sk1234567890abcdefghijkl now").as_deref(), Some("use key now"));
    }

    #[test]
    fn formats() {
        assert_eq!(format_duration(7.25), "7.2 s");
        assert_eq!(format_duration(42.0), "42 s");
        assert_eq!(format_duration(125.0), "2 min");
        assert_eq!(elapsed(7.9), "0:07");
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20805), (2026, 12, 18));
    }

    #[test]
    fn error_notices() {
        assert_eq!(error_notice("x", "Short").0, "Short");
        assert_eq!(error_notice("timeout", &"a".repeat(80)).0, "Took too long, so I stopped");
        assert_eq!(error_notice("model", &format!("HTTP 401 Unauthorized {}", "x".repeat(50))).0, "The model refused the key");
    }
}

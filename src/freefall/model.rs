//! What the windows show (AppState.swift's published state), kept apart from
//! the windows themselves so every view can borrow it at once.

use super::state::{self, BuddyState, Memory, Settings, TaskRecord};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Off,
    Connecting,
    Ready,
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub text: String,
    /// "What happened" (an error) instead of "Answer".
    pub problem: bool,
}

pub struct Model {
    pub dir: PathBuf,
    pub app_id: String,
    pub version: String,
    pub settings: Settings,
    pub status: Status,
    /// Why the brain is not there (shown under the header).
    pub note: Option<String>,
    pub label: BuddyState,
    pub label_detail: String,
    pub ask: String,
    pub listening: bool,
    pub live: bool,
    pub live_detail: String,
    pub answer: Option<Answer>,
    pub answer_note: String,
    pub tasks: Vec<TaskRecord>,
    pub session: String,
    pub memory: Memory,
    /// Texts asked before the brain was connected.
    pub pending: Vec<String>,
    /// The cmd_id a confirmation waits for.
    pub waiting_cmd: Option<String>,
    pub confirm_until: Option<f64>,
    /// Key drafts typed in Settings/Onboarding (never saved anywhere but the Credential Manager).
    pub key_error: bool,
    pub brain_provider: String,
    pub dark: bool,
    pub mic_ok: bool,
}

impl Model {
    pub fn key_saved(&self, account: &str) -> bool {
        crate::brainclient::keys::load(&self.app_id, account).is_some()
    }

    pub fn provider(&self) -> &'static state::Provider {
        state::provider(&self.settings.provider)
    }

    pub fn openai_key(&self) -> bool {
        self.key_saved("OPENAI_API_KEY")
    }

    pub fn recipients(&self) -> Vec<String> {
        state::recipients(&self.settings, self.openai_key(), self.live)
    }

    pub fn target_app(&self) -> String {
        if self.settings.capture_app { self.settings.private_app.clone() } else { String::new() }
    }

    pub fn active(&self) -> bool {
        self.listening || matches!(self.label, BuddyState::Thinking | BuddyState::Working | BuddyState::Waiting)
    }

    /// The line under the ask field: "Screen → OpenRouter, OpenAI" and similar.
    pub fn sending_text(&self) -> String {
        state::indicator(self.settings.capture_app, &self.target_app(), &self.recipients(), self.active(), self.settings.voice_local)
    }

    pub fn menu_bar_title(&self) -> String {
        state::menu_bar_title(self.settings.capture_app, &self.target_app(), &self.recipients(), self.active())
    }

    pub fn offer(&self) -> Option<state::Offer> {
        state::model_offer(&self.settings.provider, |a| self.key_saved(a))
    }

    pub fn display_label(&self) -> BuddyState {
        if self.label == BuddyState::Idle || self.label == BuddyState::Listening {
            if self.listening { BuddyState::Listening } else { BuddyState::Idle }
        } else {
            self.label
        }
    }

    pub fn current(&self) -> Option<&TaskRecord> {
        state::active_index(&self.tasks, &self.session).map(|i| &self.tasks[i])
    }

    pub fn recent(&self) -> Vec<&TaskRecord> {
        let cur = state::active_index(&self.tasks, &self.session);
        let mut v: Vec<(usize, &TaskRecord)> = self.tasks.iter().enumerate().filter(|(i, t)| Some(*i) != cur && t.state != "active" && t.state != "waiting").collect();
        v.sort_by(|a, b| b.1.started.partial_cmp(&a.1.started).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().map(|(_, t)| t).collect()
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.dir);
    }
}

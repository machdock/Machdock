//! The companion overlay (FreefallClient/UI/BuddyModel.swift, BuddyViews.swift,
//! Overlay.swift, Flight.swift): the Drop that follows the pointer, flies to
//! targets, breathes, shows its state pill, the confirmation pill with its
//! countdown, the speech bubble, ripples and guide ink. Drawn into two
//! topmost layered windows: a small one that travels with the buddy and a
//! full-screen, click-through one for ink. Both stay out of screen capture
//! unless "Let the model see Freefall" is on.

use super::gfx::{self, Canvas, Font, R, Rgba};
use super::state::{BuddyState, NOTICE_LIMIT, fit};
use super::theme::{self, Theme};
use super::ui::{Input, Ui, UiState, id};
use super::win::{self, Hw, Kind, Meta};

pub const SIZE: f32 = 28.0;
const REST: (f32, f32) = (24.0, 20.0);
const BREATH: f64 = 3.6;
const PILL_GAP: f32 = 22.0;
pub const GUIDE_INK_SECONDS: f64 = 6.0;

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    start: (f32, f32),
    control: (f32, f32),
    end: (f32, f32),
    duration: f64,
    start_time: f64,
}

impl Flight {
    pub fn plan(s: (f32, f32), t: (f32, f32), at: f64, speed: f64) -> Flight {
        let (dx, dy) = (t.0 - s.0, t.1 - s.1);
        let d = (dx * dx + dy * dy).sqrt().max(0.001);
        let mid = ((s.0 + t.0) / 2.0, (s.1 + t.1) / 2.0);
        let mut n = (-dy / d, dx / d);
        if n.1 > 0.0 || (n.1 == 0.0 && n.0 > 0.0) {
            n = (-n.0, -n.1);
        }
        let lift = (d * 0.22).min(110.0);
        let c = (mid.0 + n.0 * lift, mid.1 + n.1 * lift);
        let duration = (d as f64 / 900.0).clamp(0.55, 1.2) / speed;
        Flight { start: s, control: c, end: t, duration, start_time: at }
    }
    fn ease(u: f64) -> f64 {
        if u < 0.5 { 4.0 * u * u * u } else { 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0 }
    }
    fn progress(&self, t: f64) -> f64 {
        ((t - self.start_time) / self.duration).clamp(0.0, 1.0)
    }
    pub fn finished(&self, t: f64) -> bool {
        t >= self.start_time + self.duration
    }
    fn point(&self, e: f64) -> (f32, f32) {
        let e = e as f32;
        let (a, b, c) = ((1.0 - e) * (1.0 - e), 2.0 * (1.0 - e) * e, e * e);
        (a * self.start.0 + b * self.control.0 + c * self.end.0, a * self.start.1 + b * self.control.1 + c * self.end.1)
    }
    fn tangent(&self, e: f64) -> (f32, f32) {
        let e = e as f32;
        (
            2.0 * (1.0 - e) * (self.control.0 - self.start.0) + 2.0 * e * (self.end.0 - self.control.0),
            2.0 * (1.0 - e) * (self.control.1 - self.start.1) + 2.0 * e * (self.end.1 - self.control.1),
        )
    }
    fn pose(&self, t: f64) -> ((f32, f32), f32, f32) {
        let u = self.progress(t);
        let e = Self::ease(u);
        let tan = self.tangent(e);
        let mut angle = tan.1.atan2(tan.0).to_degrees() + 135.0;
        while angle > 180.0 {
            angle -= 360.0;
        }
        while angle < -180.0 {
            angle += 360.0;
        }
        let w = (std::f64::consts::PI * u).sin() as f32;
        let tilt = (angle * w).clamp(-40.0, 40.0);
        (self.point(e), tilt, 1.0 + 0.12 * w)
    }
    fn trail(&self, t: f64) -> Vec<((f32, f32), f32, f32)> {
        if self.finished(t) {
            return vec![];
        }
        let mut out = vec![];
        for i in 1..=12 {
            let tt = t - i as f64 * 0.022;
            if tt <= self.start_time {
                break;
            }
            let k = (i - 1) as f32 / 11.0;
            out.push((self.point(Self::ease(self.progress(tt))), 7.0 - 6.0 * k, 0.45 * (1.0 - k)));
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Bubble {
    pub text: String,
    pub transcript: bool,
    pub start: f64,
}

impl Bubble {
    fn visible(&self, t: f64) -> usize {
        let n = self.text.chars().count();
        if self.transcript {
            return n;
        }
        let per = 0.022f64.min(0.9 / n.max(1) as f64);
        (((t - self.start) / per).max(0.0) as usize).min(n)
    }
    fn fade_start(&self) -> f64 {
        let n = self.text.chars().count() as f64;
        let typed = (0.022 * n).min(0.9);
        let words = self.text.split_whitespace().count() as f64;
        self.start + typed + 3.0 + 0.04 * words
    }
    fn expired(&self, t: f64) -> bool {
        !self.transcript && t > self.fade_start() + 0.4
    }
    fn opacity(&self, t: f64) -> f32 {
        if self.transcript {
            return 1.0;
        }
        let f = self.fade_start();
        if t < f { 1.0 } else { (1.0 - (t - f) / 0.4).max(0.0) as f32 }
    }
}

#[derive(Clone, Debug)]
pub struct Confirm {
    pub id: String,
    pub summary: String,
    pub total: f64,
    pub start: f64,
    pub paused_for: f64,
    pub hover_start: Option<f64>,
}

impl Confirm {
    pub fn remaining(&self, t: f64) -> f64 {
        let paused = self.paused_for + self.hover_start.map(|h| t - h).unwrap_or(0.0);
        (self.total - (t - self.start - paused)).max(0.0)
    }
}

#[derive(Clone, Debug)]
pub enum InkShape {
    /// A point marker ring at the target.
    Point,
    Circle,
    Highlight,
    Rect,
    Arrow((f32, f32)),
    Label(String),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Ink {
    pub shape: InkShape,
    /// Global rect in physical pixels.
    pub rect: (f32, f32, f32, f32),
    pub color: Rgba,
    pub until: f64,
}

impl Ink {
    fn opacity(&self, t: f64) -> f32 {
        ((self.until - t) / 0.8).clamp(0.0, 1.0) as f32
    }
}

/// What the overlay asks the app to do.
pub enum OverlayAct {
    Stop,
    Confirm(String, bool),
}

pub struct Overlay {
    pub state: BuddyState,
    pub label_text: String,
    pub visible: bool,
    pub follow: bool,
    pub speed: f64,
    pub bubble: Option<Bubble>,
    pub confirm: Option<Confirm>,
    pub mic_level: f64,
    pub raw_level: f64,
    pub ink: Vec<Ink>,
    /// Physical pixels (global).
    tip: (f32, f32),
    tilt: f32,
    scale_pose: f32,
    breath: f32,
    shake: f32,
    trail: Vec<((f32, f32), f32, f32)>,
    velocity: (f32, f32),
    flight: Option<Flight>,
    flight_ripples: bool,
    previewing: bool,
    hold_until: Option<f64>,
    ripple: Option<((f32, f32), f64)>,
    burst: Option<f64>,
    last_advance: f64,
    last_state_change: f64,
    error_start: Option<f64>,
    state_reset: Option<f64>,
    // windows
    hw: Option<Hw>,
    ink_hw: Option<Hw>,
    ink_drawn: usize,
    ui: UiState,
    input: Input,
    win_origin: (i32, i32),
    win_scale: f32,
    pill_rect: Option<R>,
    pub see_freefall: bool,
    pub dark: bool,
    acts: Vec<OverlayAct>,
}

const WIN_W: f32 = 760.0;
const WIN_H: f32 = 300.0;
/// Where the body centre sits inside the travelling window (points).
const ANCHOR: (f32, f32) = (380.0, 110.0);

impl Overlay {
    pub fn new() -> Overlay {
        let (x, y) = win::cursor();
        Overlay {
            state: BuddyState::Idle,
            label_text: String::new(),
            visible: true,
            follow: true,
            speed: 1.0,
            bubble: None,
            confirm: None,
            mic_level: 0.0,
            raw_level: 0.0,
            ink: vec![],
            tip: (x as f32 + REST.0, y as f32 + REST.1),
            tilt: 0.0,
            scale_pose: 1.0,
            breath: 0.0,
            shake: 0.0,
            trail: vec![],
            velocity: (0.0, 0.0),
            flight: None,
            flight_ripples: true,
            previewing: false,
            hold_until: None,
            ripple: None,
            burst: None,
            last_advance: 0.0,
            last_state_change: 0.0,
            error_start: None,
            state_reset: None,
            hw: None,
            ink_hw: None,
            ink_drawn: usize::MAX,
            ui: UiState::default(),
            input: Input::default(),
            win_origin: (0, 0),
            win_scale: 1.0,
            pill_rect: None,
            see_freefall: false,
            dark: false,
            acts: vec![],
        }
    }

    fn px_scale(&self) -> f32 {
        win::scale_at(self.tip.0 as i32, self.tip.1 as i32)
    }

    pub fn set_label(&mut self, label: &str, detail: Option<&str>, now: f64) {
        let s = BuddyState::from_label(label);
        let text = if s == BuddyState::Working {
            detail.unwrap_or(label).chars().take(28).collect()
        } else if s == BuddyState::Idle {
            String::new()
        } else {
            label.to_string()
        };
        self.set_state(s, Some(text), now);
    }

    pub fn set_state(&mut self, s: BuddyState, text: Option<String>, now: f64) {
        let changed = s != self.state;
        self.state = s;
        self.label_text = text.unwrap_or_else(|| s.word().to_string());
        if changed {
            self.last_state_change = now;
        }
        self.error_start = if s == BuddyState::Error { Some(now) } else { None };
        if s == BuddyState::Done {
            self.burst = Some(now);
        }
        self.state_reset = if s == BuddyState::Error || s == BuddyState::Done { Some(now + 4.0) } else { None };
        if s != BuddyState::Waiting
            && let Some(c) = self.confirm.take()
        {
            // Leaving the waiting state answers no: the brain is blocked on the reply.
            self.previewing = false;
            self.acts.push(OverlayAct::Confirm(c.id, false));
        }
    }

    pub fn show_error(&mut self, text: &str, now: f64) {
        self.set_state(BuddyState::Error, Some(fit(text, NOTICE_LIMIT)), now);
    }

    pub fn say(&mut self, text: &str, now: f64) {
        self.bubble = Some(Bubble { text: text.to_string(), transcript: false, start: now });
    }

    pub fn transcript(&mut self, text: &str, now: f64) {
        self.bubble = Some(Bubble { text: text.to_string(), transcript: true, start: now });
    }

    pub fn request_confirm(&mut self, id: &str, summary: &str, countdown: f64, now: f64) {
        self.confirm = Some(Confirm { id: id.into(), summary: summary.into(), total: countdown.max(1.0), start: now, paused_for: 0.0, hover_start: None });
        self.state = BuddyState::Waiting;
        self.label_text = "Waiting for you".into();
        self.last_state_change = now;
        self.state_reset = None;
    }

    pub fn answer_confirm(&mut self, approved: bool, now: f64, by_user: bool) {
        let Some(c) = self.confirm.clone() else { return };
        // An approval in the first 0.5 s is ignored (a click meant for something else).
        if approved && by_user && now - c.start < 0.5 {
            return;
        }
        self.confirm = None;
        if !approved {
            self.previewing = false;
        }
        self.acts.push(OverlayAct::Confirm(c.id, approved));
        self.set_state(if approved { BuddyState::Working } else { BuddyState::Idle }, None, now);
    }

    pub fn fly(&mut self, target: (f32, f32), now: f64) {
        self.hold_until = None;
        self.previewing = false;
        self.flight_ripples = true;
        self.flight = Some(Flight::plan(self.tip, target, now, self.speed));
    }

    /// Guide `point`: fly there and stay a while.
    pub fn point(&mut self, target: (f32, f32), now: f64) {
        self.fly(target, now);
        let d = self.flight.map(|f| f.duration).unwrap_or(0.0);
        self.hold_until = Some(now + GUIDE_INK_SECONDS + d);
    }

    pub fn draw_ink(&mut self, i: Ink) {
        self.ink.push(i);
        if self.ink.len() > 24 {
            let n = self.ink.len() - 24;
            self.ink.drain(..n);
        }
    }

    pub fn clear_ink(&mut self) {
        self.ink.clear();
        self.hold_until = None;
    }

    pub fn take_acts(&mut self) -> Vec<OverlayAct> {
        std::mem::take(&mut self.acts)
    }

    /// One animation step (60 Hz). Returns true while something moves.
    pub fn advance(&mut self, now: f64) {
        let dt = if self.last_advance == 0.0 { 1.0 / 60.0 } else { (now - self.last_advance).min(0.05) };
        self.last_advance = now;
        let tau = if self.raw_level > self.mic_level { 0.04 } else { 0.18 };
        self.mic_level += (self.raw_level - self.mic_level) * (1.0 - (-dt / tau).exp());
        let (px, py) = win::cursor();
        let s = self.px_scale();
        if let Some(f) = self.flight {
            let (p, tilt, sc) = f.pose(now);
            self.tip = p;
            self.tilt = tilt;
            self.scale_pose = sc;
            self.trail = f.trail(now);
            if f.finished(now) {
                self.flight = None;
                self.trail.clear();
                self.tilt = 0.0;
                self.scale_pose = 1.0;
                if self.flight_ripples {
                    self.ripple = Some((f.end, now));
                }
            }
        } else if self.follow
            && self.state != BuddyState::Working
            && self.state != BuddyState::Waiting
            && !self.hold_until.is_some_and(|h| now < h)
        {
            let target = (px as f32 + REST.0 * s, py as f32 + REST.1 * s);
            let k = 120.0f32;
            let damp = 2.0 * k.sqrt() * 0.72;
            let dt = dt as f32;
            let ax = k * (target.0 - self.tip.0) - damp * self.velocity.0;
            let ay = k * (target.1 - self.tip.1) - damp * self.velocity.1;
            self.velocity = (self.velocity.0 + ax * dt, self.velocity.1 + ay * dt);
            self.tip = (self.tip.0 + self.velocity.0 * dt, self.tip.1 + self.velocity.1 * dt);
            self.trail.clear();
        }
        self.breath = if self.flight.is_none() && now - self.last_state_change > 2.0 {
            ((1.0 - (std::f64::consts::TAU * (now - self.last_state_change - 2.0) / BREATH).cos()) / 2.0) as f32
        } else {
            0.0
        };
        self.shake = match self.error_start {
            Some(e) if now - e < 0.4 => (6.0 * ((now - e) / 0.4 * 3.0 * std::f64::consts::TAU).sin() * (1.0 - (now - e) / 0.4)) as f32,
            _ => 0.0,
        };
        if let Some(r) = self.state_reset
            && now > r
        {
            self.state_reset = None;
            self.set_state(BuddyState::Idle, Some(String::new()), now);
        }
        if self.bubble.as_ref().is_some_and(|b| b.expired(now)) {
            self.bubble = None;
        }
        if self.confirm.as_ref().is_some_and(|c| c.remaining(now) <= 0.0) {
            // A time-out means no.
            self.answer_confirm(false, now, false);
        }
        self.ink.retain(|i| i.until >= now);
        if let Some(h) = self.hold_until
            && now >= h
        {
            self.hold_until = None;
            self.velocity = (0.0, 0.0);
        }
        if self.ripple.is_some_and(|r| now - r.1 > 0.6) {
            self.ripple = None;
        }
        if self.burst.is_some_and(|b| now - b > 0.7) {
            self.burst = None;
        }
    }

    // -----------------------------------------------------------------------
    // Windows
    // -----------------------------------------------------------------------

    fn ensure_windows(&mut self) {
        if self.hw.is_none() {
            let h = win::create(Kind::Overlay, "Freefall companion", 0, 0, 10, 10);
            win::exclude_from_capture(h, !self.see_freefall);
            self.hw = Some(h);
        }
        if self.ink_hw.is_none() {
            let h = win::create(Kind::Overlay, "Freefall drawings", 0, 0, 10, 10);
            win::exclude_from_capture(h, !self.see_freefall);
            self.ink_hw = Some(h);
        }
    }

    pub fn set_see_freefall(&mut self, on: bool) {
        self.see_freefall = on;
        for h in [self.hw, self.ink_hw].into_iter().flatten() {
            win::exclude_from_capture(h, !on);
        }
    }

    pub fn is_overlay(&self, h: Hw) -> bool {
        self.hw == Some(h)
    }

    /// Mouse input for the pill (the window is click-through elsewhere).
    pub fn input(&mut self, f: impl FnOnce(&mut Input)) {
        f(&mut self.input);
    }

    /// Renders and places the companion window; manages click-through over the pill.
    pub fn render(&mut self, theme: &Theme, now: f64) {
        self.ensure_windows();
        let Some(hw) = self.hw else { return };
        let s = self.px_scale();
        self.win_scale = s;
        let center_px = (self.tip.0 + 13.0 * s, self.tip.1 + 13.0 * s);
        let ox = (center_px.0 - ANCHOR.0 * s).round() as i32;
        let oy = (center_px.1 - ANCHOR.1 * s).round() as i32;
        self.win_origin = (ox, oy);
        // Click-through except over the pill (Overlay.swift routes clicks the same way).
        let (cx, cy) = win::cursor();
        let over_pill = self.pill_rect.is_some_and(|r| r.contains((cx - ox) as f32 / s, (cy - oy) as f32 / s));
        win::set_click_through(hw, !over_pill);
        if let Some(c) = self.confirm.as_mut() {
            if over_pill && c.hover_start.is_none() {
                c.hover_start = Some(now);
            } else if !over_pill && let Some(h) = c.hover_start.take() {
                c.paused_for += now - h;
            }
        }
        let mut canvas = Canvas::new(WIN_W, WIN_H, s);
        let input = std::mem::take(&mut self.input);
        let mut next_input = input.clone();
        next_input.pressed = false;
        next_input.released = false;
        next_input.chars.clear();
        next_input.keys.clear();
        next_input.wheel = 0.0;
        let mut ui_state = std::mem::take(&mut self.ui);
        let pill;
        {
            let mut ui = Ui::new(&mut canvas, *theme, &input, &mut ui_state, now);
            pill = self.draw(&mut ui, now);
            let _ = ui.finish();
        }
        self.ui = ui_state;
        self.input = next_input;
        self.pill_rect = pill;
        win::set_meta(hw, Meta { scale: s, margin: 0.0, ..Default::default() });
        win::present(hw, &canvas, ox, oy);
        if !win::is_visible(hw) {
            win::show(hw, false);
        }
        self.render_ink(theme, now);
    }

    fn local(&self, p: (f32, f32)) -> (f32, f32) {
        ((p.0 - self.win_origin.0 as f32) / self.win_scale, (p.1 - self.win_origin.1 as f32) / self.win_scale)
    }

    /// Draws buddy, pill and bubble into the travelling window; returns the pill rect.
    fn draw(&mut self, ui: &mut Ui, now: f64) -> Option<R> {
        let t = ui.t;
        // trail and ripple
        for (p, size, alpha) in self.trail.clone() {
            let (x, y) = self.local((p.0 + 13.0 * self.win_scale, p.1 + 13.0 * self.win_scale));
            ui.c.circle(x, y, size / 2.0, t.canopy.a(alpha));
        }
        if let Some((p, t0)) = self.ripple {
            let k = ((now - t0) / 0.6).max(0.0) as f32;
            let (x, y) = self.local(p);
            ui.c.circle_stroke(x, y, 13.0 * (0.4 + 1.2 * k), t.canopy.a((0.7 * (1.0 - k)).max(0.0)), 2.0);
        }
        if !self.visible {
            return None;
        }
        let (bx, by) = self.local(self.tip);
        // body box origin (top-left of the 28 pt box): tip is at (3, 3) inside it
        let ox = bx - 3.0 + self.shake;
        let oy = by - 3.0 - 1.5 * self.breath;
        let center = (ox + 16.0, oy + 16.0);
        draw_buddy(ui, ox, oy, self.state, self.mic_level as f32, now, self.breath, self.burst.map(|b| now - b), self.scale_pose, self.tilt);
        // bubble
        if let Some(b) = self.bubble.clone() {
            let flip = center.0 + 24.0 + 240.0 > WIN_W;
            draw_bubble(ui, &b, now, center, !flip);
        }
        // pill
        let pill_cy = center.1 + PILL_GAP + 15.0 - 2.0;
        if let Some(c) = self.confirm.clone() {
            let r = draw_confirm(ui, &c, now, center.0, pill_cy);
            if let Some(a) = r.1 {
                self.answer_confirm(a, now, true);
            }
            return Some(r.0);
        }
        if self.state != BuddyState::Idle && !self.label_text.is_empty() {
            let (r, stop) = draw_label_pill(ui, self.state, &self.label_text, now, center.0, pill_cy);
            if stop {
                self.acts.push(OverlayAct::Stop);
            }
            return Some(r);
        }
        None
    }

    fn render_ink(&mut self, theme: &Theme, now: f64) {
        let Some(hw) = self.ink_hw else { return };
        if self.ink.is_empty() {
            if self.ink_drawn != 0 {
                win::hide(hw);
                self.ink_drawn = 0;
            }
            return;
        }
        // Redraw while fading or when the set changed.
        let fading = self.ink.iter().any(|i| i.until - now < 0.8);
        if !fading && self.ink_drawn == self.ink.len() {
            return;
        }
        self.ink_drawn = self.ink.len();
        // Bounding box of all ink, in physical pixels, padded.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for i in &self.ink {
            let (x, y, w, h) = i.rect;
            let mut pts = vec![(x, y), (x + w, y + h)];
            if let InkShape::Arrow(e) = &i.shape {
                pts.push(*e);
            }
            for (px, py) in pts {
                x0 = x0.min(px);
                y0 = y0.min(py);
                x1 = x1.max(px);
                y1 = y1.max(py);
            }
        }
        let s = win::scale_at(((x0 + x1) / 2.0) as i32, ((y0 + y1) / 2.0) as i32);
        let pad = 140.0 * s;
        let (ox, oy) = ((x0 - pad).floor() as i32, (y0 - pad).floor() as i32);
        let (w, h) = ((x1 - x0 + 2.0 * pad) / s, (y1 - y0 + 2.0 * pad) / s);
        let mut canvas = Canvas::new(w.min(8000.0), h.min(8000.0), s);
        let loc = |p: (f32, f32)| ((p.0 - ox as f32) / s, (p.1 - oy as f32) / s);
        for i in &self.ink {
            let a = i.opacity(now);
            let c = i.color.a(a);
            let (x, y) = loc((i.rect.0, i.rect.1));
            let (rw, rh) = (i.rect.2 / s, i.rect.3 / s);
            match &i.shape {
                InkShape::Point => {
                    canvas.circle_stroke(x, y, 16.0, c, 3.0);
                    canvas.circle(x, y, 4.0, c);
                }
                InkShape::Circle => {
                    let r = rw.max(rh) / 2.0;
                    canvas.circle_stroke(x + rw / 2.0, y + rh / 2.0, r, c, 3.0);
                }
                InkShape::Highlight => {
                    let rr = R::new(x, y, rw, rh).inset(-3.0, -3.0);
                    canvas.rrect(rr, 6.0, c.a(0.14));
                    canvas.rrect_stroke(rr, 6.0, c, 2.5);
                }
                InkShape::Rect => {
                    if let Some(p) = gfx::rrect_path(R::new(x, y, rw, rh), 6.0) {
                        canvas.stroke_path_dash(&p, c, 2.0, Some((6.0, 4.0)));
                    }
                }
                InkShape::Arrow(e) => {
                    let (ex, ey) = loc(*e);
                    canvas.line(x, y, ex, ey, c, 3.0);
                    let ang = (ey - y).atan2(ex - x);
                    for d in [2.6f32, -2.6] {
                        let a2 = ang + d;
                        canvas.line(ex, ey, ex + 14.0 * a2.cos(), ey + 14.0 * a2.sin(), c, 3.0);
                    }
                }
                InkShape::Label(text) | InkShape::Text(text) => {
                    let f = theme::LABEL;
                    let (tw, th) = gfx::measure(text, f, Some(260.0));
                    let r = R::new(x - tw / 2.0 - 10.0, y, tw + 20.0, th + 10.0);
                    canvas.shadow_rrect(r, r.h / 2.0, Rgba::hexa(0x000000, 0.16 * a), 9.0, 0.0, 6.0);
                    canvas.rrect(r, (r.h / 2.0).min(14.0), theme.material.a(a));
                    canvas.rrect_stroke(r, (r.h / 2.0).min(14.0), theme.hairline.a(a), 0.5);
                    canvas.text(text, r.x + 10.0, r.y + 5.0, f, theme.ink.a(a), Some(260.0));
                }
            }
        }
        win::set_meta(hw, Meta { scale: s, ..Default::default() });
        win::present(hw, &canvas, ox, oy);
        if !win::is_visible(hw) {
            win::show(hw, false);
        }
    }

    pub fn hide_all(&mut self) {
        for h in [self.hw, self.ink_hw].into_iter().flatten() {
            win::hide(h);
        }
    }

}

/// BuddyView: glow, rings, burst, gradient body, shimmer, highlight, rim, glyph.
#[allow(clippy::too_many_arguments)]
pub fn draw_buddy(ui: &mut Ui, ox: f32, oy: f32, state: BuddyState, level: f32, time: f64, breath: f32, burst: Option<f64>, pose_scale: f32, tilt: f32) {
    let t = ui.t;
    let sc = (1.0 + 0.035 * breath) * pose_scale;
    let k = SIZE * sc;
    // scale/rotate around (16, 16) of the box: approximate rotation by drawing the path rotated
    let cx = ox + 16.0;
    let cy = oy + 16.0;
    let body = drop_rotated(cx, cy, sc, tilt);
    let (gc, gr, gy) = match state {
        BuddyState::Waiting | BuddyState::Paused => (t.hold.a(0.45), 7.0, 4.0),
        BuddyState::Error => (t.cutaway.a(0.4), 6.0, 4.0),
        BuddyState::Working => (t.canopy.a(0.55), 10.0, 6.0),
        _ => (t.canopy.a(0.40), 6.0, 4.0),
    };
    if state == BuddyState::Listening {
        ui.c.circle_stroke(cx, cy, 11.0 * (1.0 + level * 0.9), t.canopy.a(0.55), 1.6);
        ui.c.circle_stroke(cx, cy, 11.0 * (1.3 + level * 1.3), t.canopy.a(0.22), 1.2);
    }
    if let Some(b) = burst
        && b < 0.6
    {
        let p = (b / 0.6) as f32;
        ui.c.circle_stroke(cx, cy, 11.0 * (0.6 + 1.6 * p), t.landed.a(0.5 * (1.0 - p)), 2.0);
    }
    let Some(path) = body else { return };
    ui.c.shadow(&path, gc, gr, 0.0, gy);
    let stops = t.body(state);
    ui.c.gradient_path(&path, (ox, oy), (ox + k, oy + k), &[(0.0, stops[0]), (0.5, stops[1]), (1.0, stops[2])]);
    if state == BuddyState::Thinking {
        // shimmer band sweeping across the body
        let phase = ((time % 1.1) / 1.1) as f32;
        let x = cx - 24.0 + 48.0 * phase;
        let stops = [(0.0, Rgba::CLEAR), (0.45, Rgba::WHITE.a(0.8)), (0.7, t.sky.a(0.5)), (1.0, Rgba::CLEAR)];
        ui.c.gradient_path(&path, (x - 7.0, cy - 3.0), (x + 7.0, cy + 3.0), &stops);
    }
    // highlight ellipse
    let mut pb = tiny_skia::PathBuilder::new();
    let (hx, hy) = rot(ox + 12.5 * sc - 16.0 * sc + 16.0, oy + 12.5 * sc - 16.0 * sc + 16.0, cx, cy, tilt, sc);
    let rotr = (-45.0f32 + tilt).to_radians();
    for i in 0..=24 {
        let th = i as f32 / 24.0 * std::f32::consts::TAU;
        let (ex, ey) = (4.5 * sc * th.cos(), 3.0 * sc * th.sin());
        let (rx, ry) = (ex * rotr.cos() - ey * rotr.sin(), ex * rotr.sin() + ey * rotr.cos());
        if i == 0 {
            pb.move_to(hx + rx, hy + ry);
        } else {
            pb.line_to(hx + rx, hy + ry);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        ui.c.fill_path(&p, Rgba::WHITE.a(0.35));
    }
    ui.c.stroke_path(&path, Rgba::WHITE.a(0.95), 1.6);
    // glyph at (16, 16)
    match state {
        BuddyState::Paused | BuddyState::Waiting => {
            ui.c.rrect(R::new(cx - 3.3, cy - 3.5, 2.2, 7.0), 0.8, Rgba::WHITE);
            ui.c.rrect(R::new(cx + 1.1, cy - 3.5, 2.2, 7.0), 0.8, Rgba::WHITE);
        }
        BuddyState::Error => ui.c.text_center("!", R::new(cx - 6.0, cy - 7.0, 12.0, 14.0), Font::sans(10.0, 900), Rgba::WHITE),
        BuddyState::Done => super::comps::check(ui, cx, cy, 7.5, Rgba::WHITE, 1.8),
        _ => {}
    }
}

fn rot(x: f32, y: f32, cx: f32, cy: f32, deg: f32, _sc: f32) -> (f32, f32) {
    let a = deg.to_radians();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * a.cos() - dy * a.sin(), cy + dx * a.sin() + dy * a.cos())
}

/// The Drop path scaled by `sc` and rotated by `deg` around its body centre (cx, cy).
fn drop_rotated(cx: f32, cy: f32, sc: f32, deg: f32) -> Option<tiny_skia::Path> {
    let p = gfx::drop_path(0.0, 0.0, SIZE)?;
    let tf = tiny_skia::Transform::from_translate(-16.0, -16.0)
        .post_scale(sc, sc)
        .post_rotate(deg)
        .post_translate(cx, cy);
    p.transform(tf)
}

/// LabelPill: dot, label, stop button; floating capsule. Returns (rect, stop clicked).
fn draw_label_pill(ui: &mut Ui, state: BuddyState, text: &str, time: f64, cx: f32, cy: f32) -> (R, bool) {
    let t = ui.t;
    let f = theme::LABEL;
    let (tw, _) = gfx::measure(text, f, None);
    let w = 10.0 + 6.0 + 7.0 + tw + 7.0 + 18.0 + 4.0;
    let r = R::new(cx - w / 2.0, cy - 13.0, w, 26.0);
    floating(ui, r, 13.0);
    let dot = match state {
        BuddyState::Waiting | BuddyState::Paused => t.hold,
        BuddyState::Error => t.cutaway,
        BuddyState::Done => t.landed,
        _ => t.canopy,
    };
    let da = if state == BuddyState::Listening { 0.55 + 0.45 * (std::f64::consts::TAU * time / 1.2).cos() as f32 } else { 1.0 };
    ui.c.circle(r.x + 13.0, r.cy(), 3.0, dot.a(da));
    let tx = r.x + 23.0;
    if state == BuddyState::Thinking {
        let phase = ((time % 1.1) / 1.1) as f32;
        ui.c.text_left(text, tx, r.cy(), f, t.ink);
        // sky shimmer over the word
        let sx = tx + tw * phase;
        let band = R::new(sx - tw * 0.25, r.y + 5.0, tw * 0.5, 16.0).intersect(&R::new(tx, r.y, tw, r.h));
        ui.c.set_clip(Some(band));
        ui.c.text_left(text, tx, r.cy(), f, t.sky);
        ui.c.set_clip(None);
    } else {
        ui.c.text_left(text, tx, r.cy(), f, t.ink);
    }
    let br = R::new(r.right() - 22.0, r.cy() - 9.0, 18.0, 18.0);
    let resp = ui.area(id("pillstop"), br);
    ui.c.circle(br.cx(), br.cy(), 9.0, t.ink.a(if resp.hover { 0.16 } else { 0.10 }));
    ui.c.rrect(R::new(br.cx() - 3.5, br.cy() - 3.5, 7.0, 7.0), 1.5, t.ink);
    (r, resp.clicked)
}

/// ConfirmPill: countdown ring, summary, "in N s", Cancel and Now.
fn draw_confirm(ui: &mut Ui, c: &Confirm, now: f64, cx: f32, cy: f32) -> (R, Option<bool>) {
    let t = ui.t;
    let rem = c.remaining(now);
    let secs = rem.ceil() as i64;
    let hovering = c.hover_start.is_some();
    let lf = theme::LABEL;
    let summary = gfx::ellipsize(&c.summary, lf, 300.0);
    let (sw, _) = gfx::measure(&summary, lf, None);
    let in_s = format!("in {secs} s");
    let (iw, _) = gfx::measure(&in_s, theme::CALLOUT, None);
    let (cw, _) = gfx::measure("Cancel", lf, None);
    let (nw, _) = gfx::measure("Now", lf, None);
    let w = 6.0 + 22.0 + 8.0 + sw + 8.0 + iw + 8.0 + 0.5 + 8.0 + (cw + 18.0) + 8.0 + (nw + 18.0) + 6.0;
    let r = R::new(cx - w / 2.0, cy - 17.0, w, 34.0);
    floating(ui, r, 17.0);
    let mut x = r.x + 6.0;
    let (rx, ry) = (x + 11.0, r.cy());
    ui.c.circle_stroke(rx, ry, 9.9, if hovering { t.hold.a(0.2) } else { t.ink.a(0.12) }, 2.2);
    let frac = if c.total > 0.0 { (rem / c.total) as f32 } else { 0.0 };
    if frac > 0.0 {
        let a0 = -std::f32::consts::FRAC_PI_2;
        ui.c.arc(rx, ry, 9.9, a0, a0 + frac * std::f32::consts::TAU, t.hold, 2.2);
    }
    ui.c.text_center(&secs.to_string(), R::new(x, ry - 11.0, 22.0, 22.0), theme::MONO_STRONG, t.ink);
    x += 22.0 + 8.0;
    ui.c.text_left(&summary, x, r.cy(), lf, t.ink);
    x += sw + 8.0;
    ui.c.text_left(&in_s, x, r.cy(), theme::CALLOUT, t.ink2);
    x += iw + 8.0;
    ui.c.rrect(R::new(x, r.cy() - 9.0, 0.5, 18.0), 0.0, t.hairline_strong);
    x += 0.5 + 8.0;
    let cancel = R::new(x, r.cy() - 11.0, cw + 18.0, 22.0);
    let cr = ui.area(id("confirm-cancel"), cancel);
    ui.c.rrect(cancel, 11.0, t.ink.a(if cr.held { 0.14 } else { 0.07 }));
    ui.c.text_center("Cancel", cancel, lf, t.ink);
    x += cancel.w + 8.0;
    let nowr = R::new(x, r.cy() - 11.0, nw + 18.0, 22.0);
    let nr = ui.area(id("confirm-now"), nowr);
    if nr.held {
        ui.c.rrect(nowr, 11.0, t.canopy.a(0.10));
    }
    ui.c.text_center("Now", nowr, lf, t.canopy);
    let ans = if cr.clicked {
        Some(false)
    } else if nr.clicked {
        Some(true)
    } else {
        None
    };
    (r, ans)
}

/// SpeechBubble with its tail toward the body.
fn draw_bubble(ui: &mut Ui, b: &Bubble, now: f64, center: (f32, f32), tail_left: bool) {
    let t = ui.t;
    let shown: String = b.text.chars().take(b.visible(now)).collect();
    let a = b.opacity(now);
    let f = theme::BUBBLE;
    let maxw = 216.0;
    let (fw, _) = gfx::measure(&b.text, f, Some(maxw));
    let full_h = gfx::measure(&b.text, f, Some(maxw)).1.min(f.line_h() * 4.0);
    let w = fw.min(maxw) + 24.0 + 8.0;
    let h = full_h + 18.0;
    let y = center.1 - h / 2.0 - 4.0 * (1.0 - a);
    let x = if tail_left { center.0 + 16.0 } else { center.0 - 16.0 - w };
    let body = if tail_left { R::new(x + 8.0, y, w - 8.0, h) } else { R::new(x, y, w - 8.0, h) };
    let radius = theme::R_BUBBLE.min(h / 2.0);
    if let Some(p) = gfx::rrect_path(body, radius) {
        ui.c.shadow(&p, Rgba::hexa(0x000000, 0.16 * a), 9.0, 0.0, 6.0);
        ui.c.shadow(&p, Rgba::hexa(0x000000, 0.10 * a), 1.0, 0.0, 1.0);
        ui.c.fill_path(&p, t.material.a(a));
        // tail
        let mut pb = tiny_skia::PathBuilder::new();
        let cy = body.cy();
        if tail_left {
            pb.move_to(body.x + 1.0, cy - 5.0);
            pb.quad_to(body.x - 2.0, cy - 1.0, x, cy);
            pb.quad_to(body.x - 2.0, cy + 1.0, body.x + 1.0, cy + 5.0);
        } else {
            pb.move_to(body.right() - 1.0, cy - 5.0);
            pb.quad_to(body.right() + 2.0, cy - 1.0, x + w, cy);
            pb.quad_to(body.right() + 2.0, cy + 1.0, body.right() - 1.0, cy + 5.0);
        }
        pb.close();
        if let Some(tp) = pb.finish() {
            ui.c.fill_path(&tp, t.material.a(a));
        }
        ui.c.stroke_path(&p, t.hairline.a(a), 0.5);
    }
    let color = if b.transcript { t.ink2 } else { t.ink };
    let (_, th) = ui.c.text(&shown, body.x + 12.0, body.y + 9.0, f, color.a(a), Some(maxw));
    if b.transcript && (now % 1.0) < 0.5 {
        let lw = gfx::measure(shown.lines().last().unwrap_or(""), f, None).0.min(maxw);
        ui.c.rrect(R::new(body.x + 13.0 + lw, body.y + 9.0 + th - 16.0, 1.5, 15.0), 0.0, t.canopy);
    }
}

/// Floating surface: material, hairline 0.5, two shadows (Theme floatingSurface).
fn floating(ui: &mut Ui, r: R, radius: f32) {
    let t = ui.t;
    ui.c.shadow_rrect(r, radius, Rgba::hexa(0x000000, 0.16), 9.0, 0.0, 6.0);
    ui.c.shadow_rrect(r, radius, Rgba::hexa(0x000000, 0.10), 1.0, 0.0, 1.0);
    ui.c.rrect(r, radius, t.material);
    ui.c.rrect_stroke(r, radius, t.hairline, 0.5);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_arcs_upward_and_lands() {
        let f = Flight::plan((0.0, 0.0), (900.0, 0.0), 0.0, 1.0);
        assert!(f.control.1 < 0.0, "arc should lift up the screen");
        assert!((f.duration - 1.0).abs() < 1e-9);
        assert!(f.finished(1.0));
        let (p, _, _) = f.pose(1.0);
        assert!((p.0 - 900.0).abs() < 0.01);
    }

    #[test]
    fn confirm_pauses_while_hovered() {
        let mut c = Confirm { id: "c".into(), summary: "Press Search".into(), total: 30.0, start: 0.0, paused_for: 0.0, hover_start: None };
        assert_eq!(c.remaining(10.0), 20.0);
        c.hover_start = Some(10.0);
        assert_eq!(c.remaining(15.0), 20.0);
    }

    #[test]
    fn bubble_types_on_then_expires() {
        let b = Bubble { text: "Found one result".into(), transcript: false, start: 0.0 };
        assert!(b.visible(0.0) == 0);
        assert_eq!(b.visible(5.0), 16);
        assert!(b.expired(10.0));
        assert!(!b.expired(1.0));
    }
}

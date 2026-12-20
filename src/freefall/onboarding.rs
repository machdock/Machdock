//! First-run setup (app/Sources/FreefallApp/Onboarding*.swift): 720×700,
//! hidden title, steps Agent → What is sent → Permissions → Voice → Practice.

use super::comps::{self, Light};
use super::form;
use super::gfx::{self, Font, R, Rgba};
use super::model::Model;
use super::overlay;
use super::state::{self, BuddyState, Mode};
use super::theme::icon;
use super::ui::{Ui, id};

pub const W: f32 = 720.0;
pub const H: f32 = 700.0;

/// The onboarding palette (OnboardingStyle.swift `OB`).
#[derive(Clone, Copy)]
pub struct Ob {
    ink: Rgba,
    ink2: Rgba,
    surface: Rgba,
    card: Rgba,
    card_on: Rgba,
    action: Rgba,
    accent_text: Rgba,
    ok: Rgba,
    line: Rgba,
    sky: [Rgba; 4],
}

impl Ob {
    pub fn new(dark: bool) -> Ob {
        let p = |l: u32, d: u32| Rgba::hex(if dark { d } else { l });
        Ob {
            ink: p(0x15171C, 0xF3F4F7),
            ink2: p(0x50555F, 0xB4B9C4),
            surface: p(0xFFFFFF, 0x17191F),
            card: p(0xF6F7F9, 0x22252D),
            card_on: p(0xFFF3EE, 0x3A2620),
            action: Rgba::hex(0xC93C12),
            accent_text: p(0xB33A10, 0xFF9A78),
            ok: p(0x137A50, 0x4FD39A),
            line: p(0xD5D8DE, 0x3A3E48),
            sky: if dark {
                [Rgba::hex(0x121A33), Rgba::hex(0x1E2747), Rgba::hex(0x3B2E4A), Rgba::hex(0x5A3542)]
            } else {
                [Rgba::hex(0xA9C6F2), Rgba::hex(0xD3DCEF), Rgba::hex(0xF8D9C2), Rgba::hex(0xF6BE9E)]
            },
        }
    }
}

const TITLE3: f32 = 15.0;
const BODY: f32 = 13.0;
const CALLOUT: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Step {
    Agent = 0,
    Share = 1,
    Permissions = 2,
    Voice = 3,
    Practice = 4,
}

impl Step {
    fn from(i: i32) -> Option<Step> {
        Some(match i {
            0 => Step::Agent,
            1 => Step::Share,
            2 => Step::Permissions,
            3 => Step::Voice,
            4 => Step::Practice,
            _ => return None,
        })
    }
    /// The tab this step belongs to (Practice has none).
    fn tab(self) -> Option<usize> {
        match self {
            Step::Agent | Step::Share => Some(0),
            Step::Permissions => Some(1),
            Step::Voice => Some(2),
            Step::Practice => None,
        }
    }
    fn is_gate(self) -> bool {
        self == Step::Share
    }
}

/// OnboardingFlow (FreefallCore/Onboarding.swift).
#[derive(Clone, Debug)]
pub struct Flow {
    pub step: Step,
    pub seen: Vec<Step>,
    pub finished: bool,
}

#[derive(Clone, Copy)]
pub struct Facts {
    pub consent: bool,
    pub permissions: bool,
}

impl Default for Flow {
    fn default() -> Self {
        Flow { step: Step::Agent, seen: vec![Step::Agent], finished: false }
    }
}

impl Flow {
    pub fn can_go_back(&self) -> bool {
        self.step != Step::Agent && !self.finished
    }
    pub fn can_skip(&self) -> bool {
        matches!(self.step, Step::Agent | Step::Voice) && !self.finished
    }
    pub fn can_continue(&self, f: Facts) -> bool {
        if self.finished {
            return false;
        }
        match self.step {
            Step::Share => f.consent,
            Step::Practice => self.can_finish(f),
            _ => true,
        }
    }
    pub fn can_finish(&self, f: Facts) -> bool {
        f.consent && self.seen.contains(&Step::Share) && self.seen.contains(&Step::Permissions)
    }
    pub fn may_send(&self, f: Facts) -> bool {
        f.consent && self.seen.contains(&Step::Share) && self.step > Step::Share
    }
    fn can_enter(&self, s: Step, f: Facts) -> bool {
        s <= Step::Share || (f.consent && self.seen.contains(&Step::Share))
    }
    fn go(&mut self, s: Step) {
        self.step = s;
        if !self.seen.contains(&s) {
            self.seen.push(s);
        }
    }
    pub fn next(&mut self, f: Facts) -> bool {
        if !self.can_continue(f) {
            return false;
        }
        let Some(mut n) = Step::from(self.step as i32 + 1) else {
            self.finished = true;
            return true;
        };
        if !self.can_enter(n, f) {
            return false;
        }
        if n == Step::Permissions && f.permissions {
            if !self.seen.contains(&Step::Permissions) {
                self.seen.push(Step::Permissions);
            }
            n = Step::Voice;
        }
        self.go(n);
        true
    }
    pub fn back(&mut self) -> bool {
        if !self.can_go_back() {
            return false;
        }
        match Step::from(self.step as i32 - 1) {
            Some(p) => {
                self.go(p);
                true
            }
            None => false,
        }
    }
    pub fn skip_target(&self) -> Option<Step> {
        if !self.can_skip() {
            return None;
        }
        Some([Step::Share, Step::Permissions, Step::Voice, Step::Practice].into_iter().find(|s| *s > self.step && s.is_gate()).unwrap_or(Step::Practice))
    }
    pub fn skip(&mut self, f: Facts) -> bool {
        let Some(t) = self.skip_target() else { return false };
        if t == Step::Practice && !self.can_enter(t, f) {
            return false;
        }
        if t > Step::Permissions && !self.seen.contains(&Step::Permissions) && f.permissions {
            self.seen.push(Step::Permissions);
        }
        self.go(t);
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Guide {
    #[default]
    Idle,
    Asked,
    ClickField,
    Typing,
    PressSearch,
    Done,
}

impl Guide {
    fn caption(self) -> &'static str {
        match self {
            Guide::Idle => "Watch it search a practice app.",
            Guide::Asked => "You said: search the directory for Jev.",
            Guide::ClickField => "Clicking the search field",
            Guide::Typing => "Typing Jev",
            Guide::PressSearch => "Pressing Search",
            Guide::Done => "Done. Your pointer never moved.",
        }
    }
    fn running(self) -> bool {
        !matches!(self, Guide::Idle | Guide::Done)
    }
}

pub struct View {
    pub flow: Flow,
    pub manual_open: Option<bool>,
    pub fields: std::collections::HashMap<&'static str, String>,
    pub replacing: bool,
    pub key_note: Option<(String, bool)>,
    pub guide: Guide,
    pub guide_start: Option<f64>,
    /// Where the practice buddy is (stage points) and when it last moved.
    buddy_from: (f32, f32),
    buddy_to: (f32, f32),
    buddy_t0: f64,
}

impl Default for View {
    fn default() -> Self {
        View {
            flow: Flow::default(),
            manual_open: None,
            fields: Default::default(),
            replacing: false,
            key_note: None,
            guide: Guide::Idle,
            guide_start: None,
            buddy_from: REST,
            buddy_to: REST,
            buddy_t0: 0.0,
        }
    }
}

pub enum Act {
    Close,
    Minimize,
    Finish,
    AcceptDisclosure,
    BrainChanged,
    InstantDemo,
}

// ---------------------------------------------------------------------------
// OB components
// ---------------------------------------------------------------------------

fn f(size: f32, weight: u16) -> Font {
    Font::sans(size, weight)
}

fn ob_primary(ui: &mut Ui, ob: &Ob, x_right: f32, y: f32, text: &str, enabled: bool) -> (bool, f32) {
    let font = f(BODY, 700);
    let w = gfx::measure(text, font, None).0 + 40.0;
    let r = R::new(x_right - w, y, w, 38.0);
    let resp = ui.area(id(text) ^ 0x0B01, r);
    let a = if !enabled { 0.45 } else if resp.held { 0.85 } else { 1.0 };
    ui.c.rrect(r, 10.0, ob.action.a(a));
    ui.c.text_center(text, r, font, Rgba::WHITE.a(if enabled { 1.0 } else { 0.8 }));
    (resp.clicked && enabled, w)
}

fn ob_secondary(ui: &mut Ui, ob: &Ob, x: f32, cy: f32, text: &str, icon_glyph: Option<char>, enabled: bool) -> (bool, f32) {
    let font = f(BODY, 600);
    let iw = if icon_glyph.is_some() { 16.0 } else { 0.0 };
    let w = gfx::measure(text, font, None).0 + 32.0 + iw;
    let r = R::new(x, cy - 18.0, w, 36.0);
    let resp = ui.area(id(text) ^ 0x0B02 ^ ((x as u64) << 4), r);
    let a = if !enabled { 0.45 } else if resp.held { 0.75 } else { 1.0 };
    ui.c.rrect(r, 10.0, ob.card.a(a));
    ui.c.rrect_stroke(r, 10.0, ob.line.a(a), 1.0);
    let mut tx = r.x + 16.0;
    if let Some(g) = icon_glyph {
        ui.c.icon(g, tx + 5.0, r.cy(), 11.0, ob.ink.a(a));
        tx += iw;
    }
    ui.c.text_left(text, tx, r.cy(), font, ob.ink.a(a));
    (resp.clicked && enabled, w)
}

fn ob_text_button(ui: &mut Ui, ob: &Ob, x: f32, cy: f32, text: &str, accent: bool, lead: Option<char>) -> (bool, f32) {
    let font = f(BODY, 500);
    let lw = if lead.is_some() { 14.0 } else { 0.0 };
    let w = gfx::measure(text, font, None).0 + 8.0 + lw;
    let r = R::new(x, cy - 14.0, w, 28.0);
    let resp = ui.area(id(text) ^ 0x0B03 ^ ((x as u64) << 4), r);
    let c = if accent { ob.accent_text } else { ob.ink2 }.a(if resp.held { 0.6 } else { 1.0 });
    let mut tx = r.x + 4.0;
    if let Some(g) = lead {
        ui.c.icon(g, tx + 4.0, cy, 10.0, c);
        tx += lw;
    }
    ui.c.text_left(text, tx, cy, font, c);
    (resp.clicked, w)
}

fn ob_status_tag(ui: &mut Ui, ob: &Ob, x: f32, cy: f32, on: bool, text: &str) -> f32 {
    let font = f(CALLOUT, 600);
    let w = gfx::measure(text, font, None).0 + 20.0 + 18.0;
    let r = R::new(x, cy - 13.0, w, 26.0);
    let c = if on { ob.ok } else { ob.ink2 };
    ui.c.rrect(r, 13.0, ob.surface);
    ui.c.rrect_stroke(r, 13.0, if on { ob.ok } else { ob.line }, 1.0);
    if on {
        ui.c.circle(r.x + 10.0 + 6.5, cy, 6.5, c);
        comps::check(ui, r.x + 16.5, cy, 6.0, ob.surface, 1.5);
    } else {
        ui.c.circle_stroke(r.x + 16.5, cy, 6.0, c, 1.3);
    }
    ui.c.text_left(text, r.x + 10.0 + 13.0 + 5.0, cy, font, c);
    w
}

fn tag_width(text: &str) -> f32 {
    gfx::measure(text, f(CALLOUT, 600), None).0 + 38.0
}

/// OBSegments: capsules with a check on the selected one.
fn ob_segments(ui: &mut Ui, ob: &Ob, x: f32, cy: f32, opts: &[&str], sel: usize, key: &str) -> Option<usize> {
    let mut out = None;
    let mut cx = x;
    for (i, o) in opts.iter().enumerate() {
        let on = i == sel;
        let font = if on { f(CALLOUT, 600) } else { f(CALLOUT, 400) };
        let w = gfx::measure(o, font, None).0 + 24.0 + if on { 15.0 } else { 0.0 };
        let r = R::new(cx, cy - 15.0, w, 30.0);
        let resp = ui.area(id(key) ^ (i as u64 + 1) * 0x9E37, r);
        ui.c.rrect(r, 15.0, if on { ob.action } else { ob.surface });
        if !on {
            ui.c.rrect_stroke(r, 15.0, ob.line, 1.0);
        }
        let mut tx = r.x + 12.0;
        let col = if on { Rgba::WHITE } else { ob.ink };
        if on {
            comps::check(ui, tx + 4.0, cy, 8.0, col, 1.8);
            tx += 15.0;
        }
        ui.c.text_left(o, tx, cy, font, col);
        if resp.clicked {
            out = Some(i);
        }
        cx += w + 4.0;
    }
    out
}

/// OBSwitch: title (and detail), "On"/"Off", a 38×22 switch. Returns the new value when clicked.
fn ob_switch(ui: &mut Ui, ob: &Ob, r: R, title: &str, detail: Option<&str>, on: bool) -> Option<bool> {
    let resp = ui.area(id(title) ^ 0x0B05, r);
    let sw = R::new(r.right() - 38.0, r.cy() - 11.0, 38.0, 22.0);
    ui.c.rrect(sw, 11.0, if on { ob.action } else { ob.line });
    let kx = if on { sw.right() - 11.0 } else { sw.x + 11.0 };
    if let Some(p) = gfx::circle_path(kx, sw.cy(), 9.0) {
        ui.c.shadow(&p, Rgba::hexa(0x000000, 0.2), 1.0, 0.0, 0.5);
    }
    ui.c.circle(kx, sw.cy(), 9.0, Rgba::WHITE);
    let st = if on { "On" } else { "Off" };
    let sw_w = gfx::measure(st, f(CALLOUT, 600), None).0;
    ui.c.text_left(st, sw.x - 12.0 - sw_w, r.cy(), f(CALLOUT, 600), ob.ink2);
    let tw = sw.x - 12.0 - sw_w - 8.0 - r.x;
    let th = f(BODY, 600).line_h();
    let dh = detail.map(|d| gfx::measure(d, f(CALLOUT, 400), Some(tw)).1 + 2.0).unwrap_or(0.0);
    let ty = r.cy() - (th + dh) / 2.0;
    ui.c.text(title, r.x, ty, f(BODY, 600), ob.ink, None);
    if let Some(d) = detail {
        ui.c.text(d, r.x, ty + th + 2.0, f(CALLOUT, 400), ob.ink2, Some(tw));
    }
    if resp.clicked { Some(!on) } else { None }
}

fn switch_height(title_w: f32, detail: Option<&str>) -> f32 {
    let th = f(BODY, 600).line_h();
    th + detail.map(|d| gfx::measure(d, f(CALLOUT, 400), Some(title_w)).1 + 2.0).unwrap_or(0.0)
}

fn ob_keycap(ui: &mut Ui, ob: &Ob, x: f32, cy: f32, text: &str, small: bool) -> f32 {
    let font = if small { f(CALLOUT, 600) } else { f(TITLE3, 600) };
    let tw = gfx::measure(text, font, None).0;
    let w = (tw + if small { 14.0 } else { 24.0 }).max(if small { 32.0 } else { 44.0 });
    let h = if small { 26.0 } else { 40.0 };
    let r = R::new(x, cy - h / 2.0, w, h);
    ui.c.rrect(r.offset(0.0, 2.0), 9.0, Rgba::hexa(0x000000, 0.08));
    ui.c.rrect(r, 9.0, ob.surface);
    ui.c.rrect_stroke(r, 9.0, ob.line, 1.0);
    ui.c.text_center(text, r, font, ob.ink);
    w
}

fn wrapped(ui: &mut Ui, text: &str, x: f32, y: f32, w: f32, font: Font, c: Rgba) -> f32 {
    ui.c.text(text, x, y, font, c, Some(w)).1
}

// ---------------------------------------------------------------------------
// Heroes
// ---------------------------------------------------------------------------

const PAPER: Rgba = Rgba::hex(0xFFFFFF);
const PAPER_INK: Rgba = Rgba::hex(0x15171C);
const PAPER_INK2: Rgba = Rgba::hex(0x50555F);
const PAPER_LINE: Rgba = Rgba::hex(0xD5D8DE);
const ORANGE: Rgba = Rgba::hex(0xC93C12);
const OK_GREEN: Rgba = Rgba::hex(0x137A50);

fn mini_window(ui: &mut Ui, r: R, radius: f32, dots: f32) {
    ui.c.shadow_rrect(r, radius, Rgba::hexa(0x000000, 0.16), 14.0, 0.0, 8.0);
    ui.c.rrect(r, radius, PAPER);
    for (i, c) in [0xFF5F57u32, 0xFEBC2E, 0x28C840].iter().enumerate() {
        ui.c.circle(r.x + 10.0 + dots / 2.0 + i as f32 * (dots + 5.0), r.y + 9.0 + dots / 2.0, dots / 2.0, Rgba::hex(*c));
    }
}

fn sky_chip(ui: &mut Ui, x: f32, cy: f32, text: &str, on: bool) -> f32 {
    let font = f(13.0, 600);
    let w = gfx::measure(text, font, None).0 + 26.0 + 18.0 + if on { 18.0 } else { 0.0 };
    let r = R::new(x, cy - 16.0, w, 32.0);
    ui.c.shadow_rrect(r, 16.0, Rgba::hexa(0x000000, 0.12), 6.0, 0.0, 3.0);
    ui.c.rrect(r, 16.0, PAPER.a(if on { 1.0 } else { 0.88 }));
    if on {
        ui.c.rrect_stroke(r, 16.0, ORANGE, 2.0);
    }
    ui.c.icon(if on { icon::SCREEN } else { '\u{E731}' }, r.x + 13.0 + 6.0, cy, 12.0, PAPER_INK);
    ui.c.text_left(text, r.x + 13.0 + 18.0, cy, font, PAPER_INK);
    if on {
        let ex = r.right() - 13.0 - 6.0;
        ui.c.circle(ex, cy, 6.0, ORANGE);
        comps::check(ui, ex, cy, 6.0, Rgba::WHITE, 1.5);
    }
    w
}

fn share_art(ui: &mut Ui, area: R, recipients: &[String], private_app: Option<&str>) {
    let chips: Vec<String> = if recipients.is_empty() { vec!["This PC only".into()] } else { recipients.iter().take(3).cloned().collect() };
    let chip_w: f32 = chips.iter().map(|c| gfx::measure(c, f(13.0, 600), None).0 + 44.0 + if recipients.is_empty() { 18.0 } else { 0.0 }).fold(0.0, f32::max);
    let total = 190.0 + 22.0 + (5.0 * 5.0 + 4.0 * 6.0 + 6.0 + 12.0) + 22.0 + chip_w;
    let x0 = area.cx() - total / 2.0;
    let cy = area.cy();
    let wc = (x0 + 95.0, cy);
    if private_app.is_some() {
        ui.c.rrect(R::new(wc.0 - 46.0 - 75.0, wc.1 - 18.0 - 48.0, 150.0, 96.0), 10.0, Rgba::hexa(0x000000, 0.82));
        ui.c.rrect(R::new(wc.0 + 62.0 - 60.0, wc.1 + 26.0 - 40.0, 120.0, 80.0), 10.0, Rgba::hexa(0x000000, 0.82));
    }
    let win = R::new(wc.0 - 95.0, wc.1 - 56.0, 190.0, 112.0);
    mini_window(ui, win, 10.0, 8.0);
    ui.c.rrect(R::new(win.x + 10.0, win.y + 17.0 + 10.0, 56.0, 72.0), 5.0, Rgba::hexa(0x000000, 0.06));
    for (i, lw) in [96.0, 80.0, 104.0, 60.0].iter().enumerate() {
        ui.c.rrect(R::new(win.x + 10.0 + 56.0 + 8.0, win.y + 27.0 + i as f32 * 12.0, *lw, 5.0), 2.5, Rgba::hexa(0x000000, 0.10));
    }
    let label = private_app.map(|a| format!("Only {a}")).unwrap_or_else(|| "Your screen".into());
    let lf = f(12.0, 700);
    let lw = gfx::measure(&label, lf, None).0 + 18.0;
    let lr = R::new(wc.0 - lw / 2.0, wc.1 + 64.0 - 11.0, lw, 22.0);
    ui.c.rrect(lr, 11.0, PAPER);
    ui.c.rrect_stroke(lr, 11.0, PAPER_LINE, 1.0);
    ui.c.text_center(&label, lr, lf, PAPER_INK);
    let mut x = win.right() + 22.0;
    for _ in 0..5 {
        ui.c.circle(x + 2.5, cy, 2.5, Rgba::WHITE.a(0.9));
        x += 11.0;
    }
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x, cy - 6.0);
    pb.line_to(x + 10.0, cy);
    pb.line_to(x, cy + 6.0);
    pb.close();
    if let Some(p) = pb.finish() {
        ui.c.fill_path(&p, Rgba::WHITE);
    }
    x += 12.0 + 22.0;
    let n = chips.len() as f32;
    let mut y = cy - (n * 32.0 + (n - 1.0) * 8.0) / 2.0 + 16.0;
    for c in &chips {
        sky_chip(ui, x, y, c, recipients.is_empty());
        y += 40.0;
    }
}

fn permissions_art(ui: &mut Ui, area: R, granted: [bool; 3]) {
    let words = ["Act", "See", "Hear"];
    let glyphs = [icon::POINTER, '\u{E7F4}', icon::MIC_FILL];
    let total = 3.0 * 78.0 + 2.0 * 26.0;
    let x0 = area.cx() - total / 2.0;
    let top = area.cy() - (78.0 + 8.0 + 22.0) / 2.0;
    for i in 0..3 {
        let r = R::new(x0 + i as f32 * 104.0, top, 78.0, 78.0);
        ui.c.shadow_rrect(r, 20.0, Rgba::hexa(0x000000, 0.14), 10.0, 0.0, 5.0);
        ui.c.rrect(r, 20.0, PAPER);
        ui.c.icon(glyphs[i], r.cx(), r.cy(), 30.0, PAPER_INK);
        let (bx, by) = (r.right() - 3.0, r.y + 3.0);
        ui.c.circle(bx, by, 11.0, PAPER);
        if granted[i] {
            ui.c.circle(bx, by, 10.0, OK_GREEN);
            comps::check(ui, bx, by, 9.0, Rgba::WHITE, 2.2);
        } else {
            if let Some(p) = gfx::circle_path(bx, by, 8.5) {
                ui.c.stroke_path_dash(&p, PAPER_INK2, 2.0, Some((2.5, 2.5)));
            }
        }
        let wf = f(13.0, 700);
        let ww = gfx::measure(words[i], wf, None).0 + 18.0;
        let wr = R::new(r.cx() - ww / 2.0, r.bottom() + 8.0, ww, 22.0);
        ui.c.rrect(wr, 11.0, PAPER.a(0.9));
        ui.c.text_center(words[i], wr, wf, PAPER_INK);
    }
}

const CARD: R = R::new(150.0, 22.0, 380.0, 126.0);
const FIELD_PT: (f32, f32) = (150.0 + 16.0 + 150.0, 22.0 + 14.0 + 17.0 + 10.0 + 14.0);
const SEARCH_PT: (f32, f32) = (150.0 + 16.0 + 230.0 + 8.0 + 66.0, 22.0 + 14.0 + 17.0 + 10.0 + 20.0);
const REST: (f32, f32) = (610.0, 116.0);

fn practice_stage(ui: &mut Ui, v: &mut View, area: R) {
    let g = v.guide;
    let (ox, oy) = (area.x, area.y);
    let card = CARD.offset(ox, oy);
    ui.c.shadow_rrect(card, 12.0, Rgba::hexa(0x000000, 0.18), 18.0, 0.0, 10.0);
    ui.c.rrect(card, 12.0, PAPER);
    for (i, c) in [0xFF5F57u32, 0xFEBC2E, 0x28C840].iter().enumerate() {
        ui.c.circle(card.x + 16.0 + 4.5 + i as f32 * 14.0, card.y + 14.0 + 8.5, 4.5, Rgba::hex(*c));
    }
    ui.c.text_left("Practice: Directory", card.x + 16.0 + 37.0 + 8.0, card.y + 14.0 + 8.5, f(13.0, 600), PAPER_INK);
    let fy = card.y + 14.0 + 17.0 + 10.0;
    let field = R::new(card.x + 16.0, fy, 230.0, 28.0);
    let field_on = matches!(g, Guide::ClickField | Guide::Typing);
    ui.c.rrect(field, 7.0, PAPER);
    ui.c.rrect_stroke(field, 7.0, if field_on { ORANGE } else { PAPER_LINE }, if field_on { 2.0 } else { 1.0 });
    ui.c.icon(icon::SEARCH, field.x + 9.0 + 5.0, field.cy(), 11.0, PAPER_INK2);
    let query = if g >= Guide::Typing { "Jev" } else { "" };
    ui.c.text_left(if query.is_empty() { "Search people" } else { query }, field.x + 9.0 + 16.0, field.cy(), f(13.0, 400), if query.is_empty() { PAPER_INK2 } else { PAPER_INK });
    let sb = R::new(field.right() + 8.0, fy, 76.0, 28.0);
    let s_on = g == Guide::PressSearch;
    ui.c.rrect(sb, 7.0, Rgba::hex(0xEEF0F3));
    ui.c.rrect_stroke(sb, 7.0, if s_on { ORANGE } else { PAPER_LINE }, if s_on { 2.0 } else { 1.0 });
    ui.c.text_center("Search", sb, f(13.0, 600), PAPER_INK);
    let ry = fy + 28.0 + 10.0 + 8.0;
    let mut rx = card.x + 16.0;
    if g == Guide::Done {
        ui.c.circle(rx + 6.0, ry, 6.0, OK_GREEN);
        comps::check(ui, rx + 6.0, ry, 6.0, Rgba::WHITE, 1.5);
        rx += 18.0;
    }
    let result = if g == Guide::Done { "Results for Jev: Jev Lindqvist" } else { "No search yet" };
    ui.c.text_left(result, rx, ry, Font::mono(12.0, 400), PAPER_INK2);
    if g == Guide::Asked {
        let t = "\u{201C}Search the directory for Jev\u{201D}";
        let tf = f(13.0, 600);
        let w = gfx::measure(t, tf, None).0 + 24.0;
        let r = R::new(ox + 470.0, oy + 64.0, w, 32.0);
        ui.c.shadow_rrect(r, 16.0, Rgba::hexa(0x000000, 0.14), 8.0, 0.0, 4.0);
        ui.c.rrect(r, 16.0, PAPER);
        ui.c.text_center(t, r, tf, PAPER_INK);
    }
    // Buddy (scaled 1.4) flying between targets.
    let target = match g {
        Guide::Idle | Guide::Asked => REST,
        Guide::ClickField | Guide::Typing => FIELD_PT,
        Guide::PressSearch | Guide::Done => SEARCH_PT,
    };
    if target != v.buddy_to {
        v.buddy_from = current_buddy(v, ui.time);
        v.buddy_to = target;
        v.buddy_t0 = ui.time;
    }
    let p = current_buddy(v, ui.time);
    if ui.time - v.buddy_t0 < 0.7 {
        ui.animate = true;
    }
    let state = match g {
        Guide::Idle => BuddyState::Idle,
        Guide::Asked => BuddyState::Thinking,
        Guide::Done => BuddyState::Done,
        _ => BuddyState::Working,
    };
    // BuddyView at 1.4×, scaled about its 28 pt box's centre.
    let k = 1.4;
    let c = (ox + p.0 + 10.0, oy + p.1 + 10.0);
    let saved = ui.c.scale;
    let off = ui.c.off;
    ui.c.scale = saved * k;
    ui.c.off = (off.0 / k, off.1 / k);
    overlay::draw_buddy(ui, c.0 / k - 14.0, c.1 / k - 14.0, state, 0.0, ui.time, 0.0, None, 1.0, 0.0);
    ui.c.scale = saved;
    ui.c.off = off;
    if g.running() && g != Guide::Asked {
        let t = g.caption();
        let tf = f(12.0, 600);
        let w = gfx::measure(t, tf, None).0 + 20.0;
        let r = R::new(ox + p.0 + 30.0, oy + p.1 + 22.0, w, 26.0);
        ui.c.rrect(r, 13.0, ORANGE);
        ui.c.text_center(t, r, tf, Rgba::WHITE);
    }
    if g.running() {
        ui.animate = true;
    }
}

fn current_buddy(v: &View, time: f64) -> (f32, f32) {
    let u = ((time - v.buddy_t0) / 0.6).clamp(0.0, 1.0) as f32;
    let e = if u < 0.5 { 4.0 * u * u * u } else { 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0 };
    (v.buddy_from.0 + (v.buddy_to.0 - v.buddy_from.0) * e, v.buddy_from.1 + (v.buddy_to.1 - v.buddy_from.1) * e - (std::f32::consts::PI * u).sin() * 18.0)
}

/// Advances the practice demo (1.1 s per phase).
pub fn tick(v: &mut View, now: f64) {
    if let Some(s) = v.guide_start {
        let phases = [Guide::Asked, Guide::ClickField, Guide::Typing, Guide::PressSearch, Guide::Done];
        let i = ((now - s) / 1.1) as usize;
        v.guide = phases[i.min(4)];
        if i >= 4 {
            v.guide_start = None;
        }
    }
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

fn facts(m: &Model) -> Facts {
    Facts { consent: m.settings.disclosure_accepted(), permissions: m.mic_ok }
}

pub fn draw(ui: &mut Ui, v: &mut View, m: &mut Model, active: bool) -> Vec<Act> {
    let ob = Ob::new(ui.t.dark);
    let mut acts = vec![];
    tick(v, ui.time);
    let win = R::new(0.0, 0.0, W, H);
    comps::window_frame(ui, win, comps::WINDOW_RADIUS, ob.surface);
    ui.drag_area(R::new(0.0, 0.0, W, 60.0));
    let fx = facts(m);

    // Top bar: padding h28, top 22, bottom 12.
    let tb_cy = 22.0 + 17.0;
    ui.c.text_left("Freefall", 28.0, tb_cy, f(TITLE3, 700), ob.ink);
    let tabs = ["Agent", "Permissions", "Voice"];
    let cur_tab = v.flow.step.tab();
    let widths: Vec<f32> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let current = cur_tab == Some(i);
            gfx::measure(t, f(CALLOUT, if current { 600 } else { 500 }), None).0 + 24.0 + 5.0 + gfx::measure("3", f(CALLOUT, 700), None).0.max(9.0)
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 2.0 * 2.0 + 6.0;
    let cap = R::new(W - 28.0 - total, tb_cy - 17.0, total, 34.0);
    ui.c.rrect(cap, 17.0, ob.card);
    ui.c.rrect_stroke(cap, 17.0, ob.line, 1.0);
    let mut x = cap.x + 3.0;
    for (i, t) in tabs.iter().enumerate() {
        let current = cur_tab == Some(i);
        let done = cur_tab.map(|c| i < c).unwrap_or(true);
        let r = R::new(x, cap.y + 3.0, widths[i], 28.0);
        if current {
            ui.c.rrect(r, 14.0, ob.action);
        }
        let col = if current { Rgba::WHITE } else { ob.ink2 };
        let mut tx = r.x + 12.0;
        if done && !current {
            comps::check(ui, tx + 4.0, r.cy(), 8.0, col, 1.8);
            tx += 9.0 + 5.0;
        } else {
            tx += ui.c.text_left(&(i + 1).to_string(), tx, r.cy(), f(CALLOUT, 700), col) + 5.0;
        }
        ui.c.text_left(t, tx, r.cy(), f(CALLOUT, if current { 600 } else { 500 }), col);
        x += widths[i] + 2.0;
    }
    let mut y = 22.0 + 34.0 + 12.0;

    // Hero.
    let hero_h = match v.flow.step {
        Step::Agent | Step::Voice => 0.0,
        Step::Share => 160.0,
        Step::Permissions => 132.0,
        Step::Practice => 168.0,
    };
    if hero_h > 0.0 {
        let hr = R::new(0.0, y, W, hero_h);
        ui.c.gradient_rrect(hr, 0.0, (0.0, hr.y), (0.0, hr.bottom()), &[(0.0, ob.sky[0]), (0.33, ob.sky[1]), (0.66, ob.sky[2]), (1.0, ob.sky[3])]);
        ui.c.set_clip(Some(hr));
        match v.flow.step {
            Step::Share => {
                let app = if m.settings.capture_app { Some(if m.settings.private_app.is_empty() { "One app".to_string() } else { m.settings.private_app.clone() }) } else { None };
                share_art(ui, hr, &m.recipients(), app.as_deref());
            }
            Step::Permissions => permissions_art(ui, hr, [true, true, m.mic_ok]),
            Step::Practice => practice_stage(ui, v, hr),
            _ => {}
        }
        ui.c.set_clip(None);
        y += hero_h;
    }

    // Scrolling content.
    let footer_h = 14.0 + 38.0 + 14.0;
    let area = R::new(0.0, y, W, H - y - footer_h - 1.0);
    let sk = id("obscroll") ^ v.flow.step as u64;
    ui.begin_scroll(sk, area);
    let cx = 40.0;
    let cw = W - 80.0;
    let mut cy = area.y + 14.0;
    let (title, subtitle) = copy(v.flow.step, m.mic_ok);
    cy += wrapped(ui, title, cx, cy, cw, f(28.0, 700).tracked(-0.5), ob.ink) + 6.0;
    cy += wrapped(ui, subtitle, cx, cy, cw, f(15.0, 400), ob.ink2) + 14.0;
    cy = match v.flow.step {
        Step::Agent => agent_step(ui, &ob, v, m, cx, cy, cw, &mut acts),
        Step::Share => share_step(ui, &ob, m, cx, cy, cw, &mut acts),
        Step::Permissions => permissions_step(ui, &ob, m, cx, cy, cw),
        Step::Voice => voice_step(ui, &ob, m, cx, cy, cw),
        Step::Practice => practice_step(ui, &ob, v, m, cx, cy, cw, fx, &mut acts),
    };
    ui.end_scroll(sk, area, cy + 12.0);

    // Footer.
    let ly = H - footer_h - 1.0;
    ui.c.rrect(R::new(0.0, ly, W, 1.0), 0.0, ob.line);
    let fcy = ly + 1.0 + 14.0 + 19.0;
    if v.flow.can_go_back() {
        let (c, _) = ob_text_button(ui, &ob, 40.0, fcy, "Back", false, Some(icon::CHEVRON_LEFT));
        if c {
            v.flow.back();
        }
    }
    let primary_title = match v.flow.step {
        Step::Share => "I understand",
        Step::Practice => "Done",
        _ => "Continue",
    };
    let primary_enabled = match v.flow.step {
        Step::Share => !(m.settings.capture_app && m.settings.private_app.is_empty()),
        Step::Practice => v.flow.can_finish(fx),
        _ => true,
    };
    let (pc, pw) = ob_primary(ui, &ob, W - 40.0, fcy - 19.0, primary_title, primary_enabled);
    let mut rx = W - 40.0 - pw - 14.0;
    if v.flow.can_skip() {
        let sw = gfx::measure("Skip", f(BODY, 500), None).0 + 8.0;
        let (c, _) = ob_text_button(ui, &ob, rx - sw, fcy, "Skip", false, None);
        if c {
            v.flow.skip(fx);
        }
        rx -= sw + 14.0;
    }
    let note = match v.flow.step {
        Step::Permissions => Some(format!("{} of 3 allowed", if m.mic_ok { 3 } else { 2 })),
        Step::Practice if !v.flow.can_finish(fx) => Some("Agree to what is sent first".to_string()),
        _ => None,
    };
    if let Some(n) = note {
        let nf = f(CALLOUT, 500);
        let nw = gfx::measure(&n, nf, None).0;
        ui.c.text_left(&n, rx - nw, fcy, nf, ob.ink2);
    }
    let enter = ui.input.keys.contains(&0x0D) && ui.st.focus.is_none() && primary_enabled;
    if pc || enter {
        if v.flow.step == Step::Share {
            acts.push(Act::AcceptDisclosure);
        }
        let f2 = Facts { consent: fx.consent || v.flow.step == Step::Share, ..fx };
        if v.flow.next(f2) && v.flow.finished {
            acts.push(Act::Finish);
        }
    }
    if ui.input.keys.contains(&0x1B) && v.flow.can_go_back() && ui.st.focus.is_none() {
        v.flow.back();
    }

    comps::window_rim(ui, win, comps::WINDOW_RADIUS);
    match comps::traffic_lights(ui, 20.0, 14.0, active, false) {
        Some(Light::Close) => acts.push(Act::Close),
        Some(Light::Minimize) => acts.push(Act::Minimize),
        None => {}
    }
    acts
}

fn copy(step: Step, all: bool) -> (&'static str, &'static str) {
    match step {
        Step::Agent => ("Pick your agent", "It plans every step. Use an account already on this PC, or set one up."),
        Step::Share => ("What is sent, and to whom", "Nothing leaves your PC until you agree."),
        Step::Permissions => {
            if all {
                ("All allowed", "Freefall can see, hear and act. Nothing more to do here.")
            } else {
                ("Let Freefall see, hear and act", "Allowed ones fold away. Each button opens the right page in Windows Settings.")
            }
        }
        Step::Voice => ("Talk to it", "Pick a speech model to keep your voice on this PC. Answers appear written on screen."),
        Step::Practice => ("Try it safely", "Optional. A practice app, right here; nothing on your PC is touched."),
    }
}

const MANUAL: [(&str, &str); 6] = [("OpenAI", "OpenAI"), ("Anthropic", "Anthropic"), ("Gemini", "Gemini"), ("OpenRouter", "OpenRouter"), ("DeepSeek", "DeepSeek"), ("Local", "Ollama")];
const DEMO_LINE: &str = "Demo runs on this PC and never acts. It shows a plan and where it would act. Pick a real model to get work done.";

fn data_line(m: &Model, provider: &str) -> String {
    let mut s = m.settings.clone();
    s.provider = provider.to_string();
    if provider != m.settings.provider {
        s.model = String::new();
    }
    let r = state::recipients(&s, m.openai_key(), false);
    if r.is_empty() { "Data stays on this PC".into() } else { format!("Data goes to {}", state::list(&r)) }
}

fn pick(m: &mut Model, v: &mut View, name: &str, acts: &mut Vec<Act>) {
    if m.settings.provider != name {
        let p = state::provider(name);
        m.settings.provider = p.name.into();
        m.settings.model = p.default_model.into();
        v.replacing = false;
        v.key_note = None;
        v.fields.remove("obkey");
        acts.push(Act::BrainChanged);
    }
}

#[allow(clippy::too_many_arguments)]
fn agent_step(ui: &mut Ui, ob: &Ob, v: &mut View, m: &mut Model, x: f32, mut y: f32, w: f32, acts: &mut Vec<Act>) -> f32 {
    // First look.
    let (c, _) = ob_text_button(ui, ob, x - 4.0, y + 14.0, "See it work first: try \u{201C}scroll down\u{201D}", true, None);
    if c {
        acts.push(Act::InstantDemo);
    }
    y += 28.0 + 16.0;
    // Signed in on this PC.
    ui.c.text("Signed in on this PC", x, y, f(13.0, 600), ob.ink, None);
    let cw = gfx::measure("Check again", f(BODY, 500), None).0 + 8.0;
    ob_text_button(ui, ob, x + w - cw, y + 8.0, "Check again", true, None);
    y += 22.0 + 8.0;
    y += wrapped(ui, "No signed-in agent found on this PC. Set one up below.", x, y, w, f(CALLOUT, 400), ob.ink2) + 8.0;
    y += wrapped(ui, "Freefall only asks each tool whether it is signed in. It never opens their sign-in files.", x, y, w, f(10.0, 400), ob.ink2) + 16.0;
    // Configure manually.
    let manual = MANUAL.iter().any(|(v2, _)| *v2 == m.settings.provider);
    let key_ok = m.provider().key_account.map(|a| m.key_saved(a)).unwrap_or(true);
    let show = v.manual_open.unwrap_or(true || manual && key_ok);
    let (c, _) = ob_text_button(ui, ob, x - 4.0, y + 14.0, "Configure manually", false, Some(if show { icon::CHEVRON_DOWN } else { icon::CHEVRON_RIGHT }));
    if c {
        v.manual_open = Some(!show);
    }
    y += 28.0 + 10.0;
    if show {
        // Measure the card first: segments, key row, model row, data line.
        let inner_w = w - 28.0;
        let local = m.settings.provider == "Local";
        let mut ch = 14.0 + 30.0 + 10.0;
        if manual {
            ch += if local { gfx::measure(&local_hint(m), f(CALLOUT, 400), Some(inner_w)).1 } else { 36.0 };
            if let Some((n, _)) = &v.key_note {
                ch += 10.0 + gfx::measure(n, f(CALLOUT, 400), Some(inner_w)).1;
            }
            ch += 10.0 + 28.0 + 10.0 + f(CALLOUT, 600).line_h();
        }
        ch += 14.0;
        let card = R::new(x, y, w, ch);
        ui.c.rrect(card, 14.0, ob.card);
        let ix = x + 14.0;
        let mut iy = y + 14.0 + 15.0;
        let titles: Vec<&str> = MANUAL.iter().map(|p| p.1).collect();
        let sel = MANUAL.iter().position(|p| p.0 == m.settings.provider).unwrap_or(usize::MAX);
        if let Some(i) = ob_segments(ui, ob, ix, iy, &titles, sel, "obprov") {
            pick(m, v, MANUAL[i].0, acts);
        }
        iy += 15.0 + 10.0;
        if MANUAL.iter().any(|(v2, _)| *v2 == m.settings.provider) {
            if m.settings.provider == "Local" {
                iy += wrapped(ui, &local_hint(m), ix, iy, inner_w, f(CALLOUT, 400), ob.ink2);
            } else if let Some(acct) = m.provider().key_account {
                let rcy = iy + 18.0;
                if m.key_saved(acct) && !v.replacing {
                    let tw = ob_status_tag(ui, ob, ix, rcy, true, "Key saved in Credential Manager");
                    let (c, _) = ob_text_button(ui, ob, ix + tw + 10.0, rcy, "Replace", true, None);
                    if c {
                        v.replacing = true;
                        v.key_note = None;
                    }
                } else {
                    let bw = gfx::measure("Check and save", f(BODY, 600), None).0 + 32.0;
                    let fr = R::new(ix, rcy - 11.0, inner_w - bw - 10.0, 22.0);
                    let ph = format!("Paste your {} key", m.provider().name);
                    let text = v.fields.entry("obkey").or_default();
                    let sub = form::field(ui, id("obkey"), fr, text, &ph, true, false);
                    let can = !text.trim().is_empty();
                    let (c, _) = ob_secondary(ui, ob, fr.right() + 10.0, rcy, "Check and save", None, can);
                    if (c || sub) && can {
                        let key = std::mem::take(text);
                        let ok = crate::brainclient::keys::save(&m.app_id, acct, key.trim());
                        v.key_note = Some(if ok { ("Saved. Freefall checks the key when the brain starts.".into(), true) } else { ("Could not save to Credential Manager. Try again.".into(), false) });
                        if ok {
                            v.replacing = false;
                            acts.push(Act::BrainChanged);
                        }
                    }
                }
                iy += 36.0;
            }
            if let Some((n, ok)) = v.key_note.clone() {
                iy += 10.0;
                iy += wrapped(ui, &n, ix, iy, inner_w, f(CALLOUT, 400), if ok { ob.ok } else { ob.ink });
            }
            iy += 10.0;
            // Model row
            let mcy = iy + 14.0;
            ui.c.text_left("Model", ix, mcy, f(CALLOUT, 600), ob.ink2);
            let mf = v.fields.entry("obmodel").or_insert_with(|| m.settings.model.clone());
            if ui.st.focus != Some(id("obmodel")) && *mf != m.settings.model {
                *mf = m.settings.model.clone();
            }
            let sub = form::field(ui, id("obmodel"), R::new(ix + 60.0, mcy - 11.0, 260.0, 22.0), mf, m.provider().default_model, false, true);
            if sub {
                m.settings.model = mf.trim().to_string();
                acts.push(Act::BrainChanged);
            }
            iy += 28.0 + 10.0;
            let dl = data_line(m, &m.settings.provider.clone());
            ui.c.text(&dl, ix, iy, f(CALLOUT, 600), ob.ink, None);
        }
        y = card.bottom() + 16.0;
    }
    if m.settings.provider == "Demo" {
        let tw = tag_width("Demo model");
        ob_status_tag(ui, ob, x, y + 13.0, true, "Demo model");
        let h = wrapped(ui, DEMO_LINE, x + tw + 10.0, y, w - tw - 10.0, f(CALLOUT, 400), ob.ink2);
        y += h.max(26.0);
    } else {
        let (c, _) = ob_text_button(ui, ob, x - 4.0, y + 14.0, "Just looking? Use the Demo model", true, None);
        if c {
            pick(m, v, "Demo", acts);
        }
        y += 28.0;
    }
    y
}

fn local_hint(m: &Model) -> String {
    let model = if m.settings.model.is_empty() { m.provider().default_model.to_string() } else { m.settings.model.clone() };
    format!("Runs on this PC with Ollama. Install Ollama, then run: ollama pull {model}")
}

#[allow(clippy::too_many_arguments)]
fn share_step(ui: &mut Ui, ob: &Ob, m: &mut Model, x: f32, mut y: f32, w: f32, acts: &mut Vec<Act>) -> f32 {
    let text = state::first_run_text(&m.recipients(), m.settings.voice_local, m.settings.memory_enabled);
    let tf = f(TITLE3, 500);
    let th = gfx::measure(&text, tf, Some(w - 32.0)).1;
    let card = R::new(x, y, w, th + 32.0);
    ui.c.rrect(card, 14.0, ob.card);
    ui.c.rrect(R::new(card.x, card.y + 14.0, 4.0, card.h - 28.0), 2.0, ob.action);
    ui.c.text(&text, x + 16.0, y + 16.0, tf, ob.ink, Some(w - 32.0));
    y += card.h + 14.0;
    y += wrapped(ui, "Want your voice to stay on this PC? Turn on Voice stays on this PC in Settings > Voice: speech is turned into text here, and only the text of your request is sent.", x, y, w, f(CALLOUT, 400), ob.ink2) + 14.0;
    let scy = y + 15.0;
    let lw = ui.c.text_left("Share", x, scy, f(CALLOUT, 600), ob.ink2);
    let sel = if m.settings.capture_app { 1 } else { 0 };
    if let Some(i) = ob_segments(ui, ob, x + lw + 12.0, scy, &["Whole screen", "Private mode: one app"], sel, "obshare") {
        m.settings.capture_app = i == 1;
        acts.push(Act::BrainChanged);
    }
    y += 30.0 + 14.0;
    if m.settings.capture_app {
        let acy = y + 11.0;
        let lw = ui.c.text_left("App to share", x, acy, f(CALLOUT, 600), ob.ink2);
        let cur = if m.settings.private_app.is_empty() { "Pick an app".to_string() } else { m.settings.private_app.clone() };
        let pr = R::new(x + lw + 10.0, acy - 11.0, 220.0, 22.0);
        if ui.popup_button(id("obapp"), pr, &cur) {
            let apps = super::sys::window_apps();
            let mut items: Vec<(u32, &str, bool)> = vec![(1, "Pick an app", m.settings.private_app.is_empty())];
            for (i, a) in apps.iter().enumerate() {
                items.push(((i + 2) as u32, a.as_str(), *a == m.settings.private_app));
            }
            let pick = super::win::popup_menu(&items, super::win::cursor());
            if pick == 1 {
                m.settings.private_app.clear();
            } else if pick >= 2 {
                m.settings.private_app = apps[pick as usize - 2].clone();
            }
            acts.push(Act::BrainChanged);
        }
        y += 22.0 + 14.0;
        y += wrapped(ui, &format!("{}.", m.sending_text()), x, y, w, f(CALLOUT, 400), ob.ink2);
    } else {
        y += wrapped(ui, &format!("{} Turn it on here or later in Settings > Privacy.", state::PRIVATE_MODE_HINT), x, y, w, f(CALLOUT, 400), ob.ink2);
    }
    y
}

fn permissions_step(ui: &mut Ui, ob: &Ob, m: &Model, x: f32, mut y: f32, w: f32) -> f32 {
    let infos = [
        ("Mouse and keyboard", "Press buttons and type for you. Stops the moment you touch the mouse.", icon::POINTER, true),
        ("Screen capture", "See your screen, so it knows where to click.", '\u{E7F4}', true),
        ("Microphone", "Hear you while you hold the talk keys.", icon::MIC_FILL, m.mic_ok),
    ];
    let current = infos.iter().position(|i| !i.3);
    for (i, (name, why, glyph, ok)) in infos.iter().enumerate() {
        if *ok {
            let r = R::new(x, y, w, 40.0);
            ui.c.rrect(r, 12.0, ob.card);
            ui.c.rrect_stroke(r, 12.0, ob.ok, 1.5);
            ui.c.icon(*glyph, r.x + 14.0 + 9.0, r.cy(), 14.0, ob.ink2);
            ui.c.text_left(name, r.x + 14.0 + 18.0 + 12.0, r.cy(), f(BODY, 600), ob.ink);
            let tw = tag_width("Allowed");
            ob_status_tag(ui, ob, r.right() - 14.0 - tw, r.cy(), true, "Allowed");
            y += 40.0 + 10.0;
        } else {
            let cur = current == Some(i);
            let bw = gfx::measure("Open Settings", f(BODY, 700), None).0 + 40.0;
            let tag = if cur { "Next" } else { "Not yet" };
            let tw = tag_width(tag);
            let text_w = w - 28.0 - 40.0 - 14.0 - 8.0 - tw - 14.0 - bw - 14.0;
            let wh = gfx::measure(why, f(CALLOUT, 400), Some(text_w)).1;
            let h = (f(TITLE3, 600).line_h() + 3.0 + wh).max(40.0) + 28.0;
            let r = R::new(x, y, w, h);
            ui.c.rrect(r, 14.0, if cur { ob.card_on } else { ob.card });
            ui.c.rrect_stroke(r, 14.0, if cur { ob.action } else { ob.line }, if cur { 2.0 } else { 1.0 });
            let ib = R::new(r.x + 14.0, r.cy() - 20.0, 40.0, 40.0);
            ui.c.rrect(ib, 10.0, ob.surface);
            ui.c.icon(*glyph, ib.cx(), ib.cy(), 17.0, ob.ink);
            let tx = ib.right() + 14.0;
            let ty = r.cy() - (f(TITLE3, 600).line_h() + 3.0 + wh) / 2.0;
            ui.c.text(name, tx, ty, f(TITLE3, 600), ob.ink, None);
            ui.c.text(why, tx, ty + f(TITLE3, 600).line_h() + 3.0, f(CALLOUT, 400), ob.ink2, Some(text_w));
            let bx = r.right() - 14.0;
            let clicked = if cur {
                ob_primary(ui, ob, bx, r.cy() - 19.0, "Open Settings", true).0
            } else {
                let sw = gfx::measure("Open Settings", f(BODY, 600), None).0 + 32.0;
                ob_secondary(ui, ob, bx - sw, r.cy(), "Open Settings", None, true).0
            };
            if clicked {
                super::sys::open_uri("ms-settings:privacy-microphone");
            }
            ob_status_tag(ui, ob, bx - bw - 14.0 - tw, r.cy(), false, tag);
            y += h + 10.0;
        }
    }
    if !m.mic_ok {
        y += 2.0;
        y += wrapped(ui, "Not now? Continue, and turn them on later in Settings > Privacy.", x, y, w, f(CALLOUT, 400), ob.ink2);
    }
    y
}

fn voice_step(ui: &mut Ui, ob: &Ob, m: &mut Model, x: f32, mut y: f32, w: f32) -> f32 {
    let cy = y + 20.0;
    let mut cx = x;
    cx += ui.c.text_left("Hold", cx, cy, f(TITLE3, 600), ob.ink) + 10.0;
    cx += ob_keycap(ui, ob, cx, cy, "Ctrl", false) + 6.0;
    cx += ui.c.text_left("+", cx, cy, f(TITLE3, 600), ob.ink2) + 6.0;
    cx += ob_keycap(ui, ob, cx, cy, "Space", false) + 10.0;
    ui.c.text_left("to talk, in any app.", cx, cy, f(TITLE3, 600), ob.ink);
    y += 40.0 + 16.0;
    ui.c.text("Speech to text", x, y, f(13.0, 600), ob.ink, None);
    y += 22.0;
    // The list card: cloud, and voice that stays on this PC.
    let rows: [(&str, &str, bool); 2] = [
        ("Cloud", "No download. Your voice goes with your request, to the companies you agreed to.", !m.settings.voice_local),
        ("On this PC (Whisper server)", "Your speech is turned into text by a Whisper server on this PC (http://127.0.0.1:8178). Set it up once, then pick it here.", m.settings.voice_local),
    ];
    let tw = w - 24.0 - 22.0 - 12.0 - 8.0 - 80.0;
    let hs: Vec<f32> = rows.iter().map(|r| f(BODY, 600).line_h() + 2.0 + gfx::measure(r.1, f(CALLOUT, 400), Some(tw)).1 + 16.0).collect();
    let card = R::new(x, y, w, hs.iter().sum::<f32>() + 1.0);
    ui.c.rrect(card, 14.0, ob.card);
    ui.c.rrect_stroke(card, 14.0, ob.line, 1.0);
    let mut ry = y;
    for (i, (name, line, on)) in rows.iter().enumerate() {
        if i > 0 {
            ui.c.rrect(R::new(x + 46.0, ry, w - 46.0, 1.0), 0.0, ob.line);
        }
        let rcy = ry + hs[i] / 2.0;
        if *on {
            ui.c.circle(x + 12.0 + 11.0, rcy, 7.5, ob.accent_text);
            comps::check(ui, x + 23.0, rcy, 7.0, ob.card, 1.6);
        } else {
            ui.c.icon(if i == 0 { '\u{E753}' } else { '\u{E7F4}' }, x + 23.0, rcy, 15.0, ob.ink2);
        }
        let tx = x + 12.0 + 22.0 + 12.0;
        let ty = ry + 8.0;
        ui.c.text(name, tx, ty, f(BODY, 600), ob.ink, None);
        ui.c.text(line, tx, ty + f(BODY, 600).line_h() + 2.0, f(CALLOUT, 400), ob.ink2, Some(tw));
        if *on {
            let w2 = tag_width("In use");
            ob_status_tag(ui, ob, card.right() - 12.0 - w2, rcy, true, "In use");
        } else {
            let bw = gfx::measure("Use", f(BODY, 600), None).0 + 32.0;
            let (c, _) = ob_secondary(ui, ob, card.right() - 12.0 - bw, rcy, "Use", None, true);
            if c {
                m.settings.voice_local = i == 1;
            }
        }
        ry += hs[i];
    }
    y = card.bottom() + 16.0;
    let sr = R::new(x, y, w, 44.0);
    if let Some(on) = ob_switch(ui, ob, sr, "Also speak replies", Some("Off by default. Answers are always written on screen; this reads them out loud too."), m.settings.reply_voice) {
        m.settings.reply_voice = on;
    }
    y + 44.0
}

#[allow(clippy::too_many_arguments)]
fn practice_step(ui: &mut Ui, ob: &Ob, v: &mut View, m: &mut Model, x: f32, mut y: f32, w: f32, fx: Facts, acts: &mut Vec<Act>) -> f32 {
    let cy = y + 18.0;
    let title = if v.guide == Guide::Idle { "Show me" } else { "Run again" };
    let (c, bw) = ob_secondary(ui, ob, x, cy, title, Some(icon::PLAY), !v.guide.running());
    if c {
        v.guide_start = Some(ui.time);
        v.guide = Guide::Asked;
    }
    ui.c.text_left(v.guide.caption(), x + bw + 12.0, cy, f(BODY, 500), ob.ink2);
    y += 36.0 + 12.0;
    let may = v.flow.may_send(fx);
    let (c, dw) = ob_text_button(ui, ob, x - 4.0, y + 14.0, "Or try \u{201C}scroll down\u{201D} on your screen", true, None);
    if c && may {
        acts.push(Act::InstantDemo);
    }
    if !may {
        ui.c.rrect(R::new(x - 4.0, y, dw, 28.0), 4.0, ob.surface.a(0.55));
    }
    y += 28.0 + 12.0;
    let mcy = y + 15.0;
    let lw = ui.c.text_left("Mode", x, mcy, f(CALLOUT, 600), ob.ink2);
    let sel = if m.settings.mode == Mode::Guide { 1 } else if m.settings.mode == Mode::Background { 0 } else { usize::MAX };
    if let Some(i) = ob_segments(ui, ob, x + lw + 12.0, mcy, &["Background: acts for you", "Guide: points, you click"], sel, "obmode") {
        m.settings.mode = if i == 0 { Mode::Background } else { Mode::Guide };
    }
    y += 30.0 + 12.0;
    // Safety rows.
    let r1 = y + 13.0;
    let mut kx = x;
    kx += ob_keycap(ui, ob, kx, r1, "esc", true) + 4.0;
    kx += ob_keycap(ui, ob, kx, r1, "esc", true);
    ui.c.text_left("Press Esc twice to stop everything, any time.", x + 80.0, r1, f(BODY, 400), ob.ink);
    let _ = kx;
    y += 26.0 + 6.0;
    let r2 = y + 13.0;
    ui.c.icon('\u{E7C1}', x + 34.0, r2, 16.0, ob.ink);
    let t2 = if m.settings.confirm_risky { "It asks first before sends, deletes, purchases, payments and passwords." } else { "Asking first is off. Turn it on in Settings > Safety." };
    ui.c.text_left(t2, x + 80.0, r2, f(BODY, 400), ob.ink);
    y += 26.0 + 12.0;
    // Switches card.
    let card = R::new(x, y, w, 14.0 + 22.0 + 10.0 + 1.0 + 10.0 + 44.0 + 14.0);
    ui.c.rrect(card, 14.0, ob.card);
    let s1 = R::new(x + 14.0, y + 14.0, w - 28.0, 22.0);
    if let Some(on) = ob_switch(ui, ob, s1, "Open Freefall at login", None, m.settings.open_at_login) {
        m.settings.open_at_login = on;
        super::sys::set_run_at_login(on, &m.dir);
    }
    ui.c.rrect(R::new(x + 14.0, s1.bottom() + 10.0, w - 28.0, 1.0), 0.0, ob.line);
    let s2 = R::new(x + 14.0, s1.bottom() + 21.0, w - 28.0, 44.0);
    let _ = switch_height(w, None);
    if let Some(on) = ob_switch(ui, ob, s2, "Remember my recent tasks", Some("Kept on this PC. A short summary goes with each request."), m.settings.memory_enabled) {
        m.settings.memory_enabled = on;
    }
    y = card.bottom() + 12.0;
    let ocy = y + 13.0;
    let kw = ob_keycap(ui, ob, x, ocy, "Ctrl Alt Space", true);
    ui.c.text_left("opens Freefall from any app, even when its tray icon is hidden.", x + kw + 10.0, ocy, f(CALLOUT, 400), ob.ink2);
    y + 26.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_needs_consent_before_permissions() {
        let mut f = Flow::default();
        let no = Facts { consent: false, permissions: true };
        assert!(f.next(no));
        assert_eq!(f.step, Step::Share);
        assert!(!f.next(no));
        let yes = Facts { consent: true, permissions: true };
        assert!(f.next(yes));
        // Permissions all granted: folded away, straight to Voice.
        assert_eq!(f.step, Step::Voice);
        assert!(f.next(yes));
        assert_eq!(f.step, Step::Practice);
        assert!(f.can_finish(yes));
        assert!(f.next(yes));
        assert!(f.finished);
    }

    #[test]
    fn skip_from_agent_goes_to_the_gate() {
        let mut f = Flow::default();
        assert!(f.skip(Facts { consent: false, permissions: false }));
        assert_eq!(f.step, Step::Share);
    }
}

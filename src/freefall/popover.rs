//! The menu-bar popover (app/Sources/FreefallApp/PopoverView.swift), 360 pt
//! wide, opened from the tray icon.

use super::comps::{self, clamp_lines, middle_truncate};
use super::gfx::{self, Font, R, Rgba};
use super::model::{Model, Status};
use super::state::{self, BuddyState, Mode, StepStatus};
use super::theme::{self, icon};
use super::ui::{Ui, id};

pub const WIDTH: f32 = 360.0;
const PAD: f32 = theme::POPOVER_PAD;

pub enum Act {
    Ask(String),
    Mic,
    Live(bool),
    Mode(Mode),
    Settings,
    SettingsPane(usize),
    History,
    Quit,
    Retry,
    Dismiss,
    Copy,
    Insert,
    CopyReport,
    Stop,
    UseOffer(&'static str),
    Close,
}

/// Draws the popover; returns its content height and the actions taken.
pub fn draw(ui: &mut Ui, m: &mut Model, talk_key: &str) -> (f32, Vec<Act>) {
    let t = ui.t;
    let mut acts = vec![];
    let w = WIDTH;
    let h_total = ui.c.height() - 2.0 * ui.c.off.1;
    // Background: the popover material with the macOS corner radius.
    let bg = R::new(0.0, 0.0, w, h_total);
    ui.c.shadow_rrect(bg, theme::R_POPOVER, Rgba::hexa(0x000000, if t.dark { 0.5 } else { 0.22 }), 18.0, 0.0, 8.0);
    ui.c.rrect(bg, theme::R_POPOVER, if t.dark { Rgba::hex(0x24262D) } else { Rgba::hex(0xF7F7F8) });
    if t.dark {
        ui.c.rrect_stroke(bg, theme::R_POPOVER, Rgba::hexa(0xFFFFFF, 0.14), 0.5);
    } else {
        ui.c.rrect_stroke(bg, theme::R_POPOVER, Rgba::hexa(0x000000, 0.14), 0.5);
    }

    // Header: padding h14, top 12, bottom 10.
    let mut y = 12.0;
    let hh = 24.0;
    let cy = y + hh / 2.0;
    comps::drop_mark(ui, PAD, cy - 8.0, 16.0);
    ui.c.text_left("Freefall", PAD + 16.0 + 8.0, cy, theme::HEADLINE, t.ink);
    let gear = R::new(w - PAD - 24.0, cy - 12.0, 24.0, 24.0);
    if comps::gear_button(ui, gear) {
        acts.push(Act::Settings);
    }
    let (word, dot) = match m.status {
        Status::Off => ("Not connected", t.ink3),
        Status::Connecting => ("Connecting", t.hold),
        Status::Unreachable => ("Not reachable", t.cutaway),
        Status::Ready => {
            let s = m.display_label();
            if s == BuddyState::Idle {
                ("Ready", t.landed)
            } else {
                (s.word(), dot_color(&t, s))
            }
        }
    };
    let (ww, _) = gfx::measure(word, theme::CAPTION, None);
    let sx = gear.x - 8.0 - ww;
    ui.c.text_left(word, sx, cy, theme::CAPTION, t.ink2);
    comps::status_dot(ui, sx - 6.0 - 3.0, cy, dot);
    y += hh + 10.0;

    let inner = w - 2.0 * PAD;
    // Brain problem / sending line.
    if let Some(note) = m.note.clone().filter(|_| m.status != Status::Ready) {
        let failed = m.status == Status::Unreachable;
        let tx = PAD + 19.0;
        if failed {
            ui.c.icon(icon::WARNING, PAD + 6.0, y + 8.0, 11.0, t.cutaway);
        } else {
            spinner(ui, PAD + 6.0, y + 8.0);
        }
        let retry_w = comps::link_width("Retry");
        let note_w = inner - 19.0 - retry_w - 8.0;
        let (_, nh) = ui.c.text(&note, tx, y, theme::CALLOUT, t.ink2, Some(note_w));
        if failed && comps::link_button(ui, w - PAD - retry_w, y, "Retry") {
            acts.push(Act::Retry);
        }
        y += nh + 8.0;
    } else if m.status == Status::Ready {
        let text = clamp_lines(&m.sending_text(), theme::CALLOUT, inner - 14.0, 2);
        ui.c.circle(PAD + 3.0, y + 8.0, 3.0, t.canopy);
        let (_, nh) = ui.c.text(&text, PAD + 14.0, y, theme::CALLOUT, t.ink2, Some(inner - 14.0));
        y += nh + 8.0;
    }

    // Model offer card.
    if let Some(offer) = m.offer() {
        let pad = 10.0;
        let note_h = gfx::measure(&offer.note, theme::CALLOUT, Some(inner - 2.0 * pad - 18.0)).1;
        let card = R::new(PAD, y, inner, pad + note_h + 8.0 + 28.0 + pad);
        ui.c.rrect(card, 10.0, t.surface_sunken);
        ui.c.rrect_stroke(card, 10.0, t.hold.a(0.6), 1.0);
        ui.c.icon(icon::WARNING, card.x + pad + 6.0, card.y + pad + 8.0, 11.0, t.hold);
        ui.c.text(&offer.note, card.x + pad + 18.0, card.y + pad, theme::CALLOUT, t.ink, Some(inner - 2.0 * pad - 18.0));
        let by = card.y + pad + note_h + 8.0;
        let (clicked, bw) = comps::primary_button(ui, card.x + pad, by, &offer.title);
        if clicked && let Some(p) = offer.provider {
            acts.push(Act::UseOffer(p));
        }
        if comps::link_button(ui, card.x + pad + bw + 12.0, by + 7.0, "Other models") {
            acts.push(Act::SettingsPane(2));
        }
        y = card.bottom() + 10.0;
    }

    // Ask field: h40, sunken r8, canopy stroke when focused.
    let field = R::new(PAD, y, inner, 40.0);
    let fid = id("askfield");
    let focused = ui.st.focus == Some(fid);
    ui.c.rrect(field, theme::R_FIELD, t.surface_sunken);
    if focused {
        ui.c.rrect_stroke(field, theme::R_FIELD, t.canopy.a(0.6), 1.5);
    } else {
        ui.c.rrect_stroke(field, theme::R_FIELD, t.hairline, 0.5);
    }
    let mic = R::new(field.x + 6.0, field.cy() - 14.0, 28.0, 28.0);
    let mr = ui.area(id("mic"), mic);
    if m.listening {
        ui.c.circle(mic.cx(), mic.cy(), 14.0, t.canopy);
        ui.c.icon(icon::MIC_FILL, mic.cx(), mic.cy(), 11.0, Rgba::WHITE);
    } else {
        if mr.hover {
            ui.c.circle(mic.cx(), mic.cy(), 14.0, t.canopy_soft);
        }
        ui.c.circle_stroke(mic.cx(), mic.cy(), 13.4, t.canopy, 1.2);
        ui.c.icon(icon::MIC_FILL, mic.cx(), mic.cy(), 11.0, t.canopy);
    }
    if mr.clicked {
        acts.push(Act::Mic);
    }
    let tr = R::new(mic.right() + 8.0, field.y, field.right() - 8.0 - mic.right() - 8.0, field.h);
    let (submitted, _) = ui.text_input(fid, tr, &mut m.ask, "Ask Freefall to do something", theme::BODY, t.ink, false);
    if submitted && !m.ask.trim().is_empty() {
        acts.push(Act::Ask(std::mem::take(&mut m.ask)));
    }
    y = field.bottom() + 6.0;

    // Talk hint.
    let hcy = y + 10.0;
    let mut x = PAD;
    x += ui.c.text_left("Hold", x, hcy, theme::CAPTION, t.ink2) + 6.0;
    x += comps::keycap(ui, x, hcy, talk_key) + 6.0;
    ui.c.text_left("to talk from any app", x, hcy, theme::CAPTION, t.ink2);
    let inst = "Instant: \u{201C}scroll down\u{201D}";
    let (iw, _) = gfx::measure(inst, theme::CAPTION, None);
    ui.c.text_left(inst, w - PAD - iw, hcy, theme::CAPTION, t.ink3);
    y += 20.0;

    // Mode section: top 10, bottom 12.
    y += 10.0;
    let row_h = 34.0;
    let lcy = y + row_h / 2.0 - 1.5;
    let live_on = m.live;
    ui.c.circle(PAD + 3.0, lcy, 3.0, if live_on { t.canopy } else { t.ink3 });
    ui.c.text("Live", PAD + 14.0, lcy - 16.0, theme::LABEL, t.ink, None);
    let sub = if live_on {
        if m.live_detail.is_empty() { "Listening and watching".to_string() } else { m.live_detail.clone() }
    } else {
        "Talk while it watches and acts".to_string()
    };
    ui.c.text(&gfx::ellipsize(&sub, theme::CAPTION, inner - 60.0), PAD + 14.0, lcy + 1.0, theme::CAPTION, t.ink2, None);
    let mut on = live_on;
    if ui.canopy_switch(id("live"), w - PAD - 32.0, lcy, &mut on) {
        acts.push(Act::Live(on));
    }
    y += row_h + 3.0 + 6.0;
    let seg = R::new(PAD, y, inner, 28.0);
    let prov = m.provider();
    let mode = m.settings.mode;
    if let Some(nm) = comps::mode_segments(ui, seg, mode, m.settings.drive_consent) {
        acts.push(Act::Mode(nm));
    }
    y = seg.bottom() + 6.0;
    let note = if prov.scripted() && mode != Mode::Guide {
        "The Demo model always runs as a dry run (or Guide): it plans and clicks nothing."
    } else {
        mode.note()
    };
    let (_, nh) = ui.c.text(note, PAD, y, theme::CALLOUT, t.ink2, Some(inner));
    y += nh + 12.0;

    // Activity.
    if let Some(ans) = m.answer.clone() {
        comps::hairline(ui, 0.0, y, w);
        y += 14.0;
        let header = if ans.problem { "What happened" } else { "Answer" };
        if comps::section_header(ui, PAD, y, inner, header, Some("Dismiss")) {
            acts.push(Act::Dismiss);
        }
        y += 20.0;
        let body = clamp_lines(&ans.text, theme::BODY, inner - 20.0, 6);
        let bh = gfx::measure(&body, theme::BODY, Some(inner - 20.0)).1;
        let card = R::new(PAD, y, inner, 10.0 + bh + 10.0 + 28.0 + 10.0);
        ui.c.rrect(card, 10.0, t.surface_sunken);
        ui.c.text(&body, card.x + 10.0, card.y + 10.0, theme::BODY, t.ink, Some(inner - 20.0));
        let by = card.y + 10.0 + bh + 10.0;
        let mut bx = card.x + 10.0;
        let (c1, w1) = comps::secondary_button(ui, bx, by, "Copy");
        if c1 {
            acts.push(Act::Copy);
        }
        bx += w1 + 8.0;
        if ans.problem {
            let (c2, w2) = comps::secondary_button(ui, bx, by, "Copy a report");
            if c2 {
                acts.push(Act::CopyReport);
            }
            bx += w2 + 8.0;
        } else {
            let (c2, w2) = comps::secondary_button(ui, bx, by, "Insert");
            if c2 {
                acts.push(Act::Insert);
            }
            bx += w2 + 8.0;
        }
        if !m.answer_note.is_empty() {
            ui.c.text_left(&m.answer_note, bx + 2.0, by + 14.0, theme::CAPTION, t.ink2);
        }
        y = card.bottom() + 14.0;
    }

    if let Some(task) = m.current().cloned() {
        comps::hairline(ui, 0.0, y, w);
        y += 14.0;
        comps::section_header(ui, PAD, y, inner, "Now", None);
        y += 20.0;
        let steps_h = task.steps.len() as f32 * 24.0;
        let card = R::new(PAD, y, inner, 10.0 + 22.0 + 8.0 + steps_h + 10.0);
        ui.c.rrect(card, 10.0, t.surface_sunken);
        let hy = card.y + 10.0 + 11.0;
        // Stop capsule
        let (lw, _) = gfx::measure("Stop", theme::LABEL, None);
        let stop = R::new(card.right() - 10.0 - (7.0 + 5.0 + lw + 14.0), hy - 11.0, 7.0 + 5.0 + lw + 14.0, 22.0);
        let sr = ui.area(id("nowstop"), stop);
        ui.c.rrect(stop, 11.0, if sr.held { t.surface.mix(t.ink, 0.08) } else { t.surface });
        ui.c.rrect_stroke(stop, 11.0, t.hairline_strong, 0.5);
        ui.c.rrect(R::new(stop.x + 7.0, hy - 3.5, 7.0, 7.0), 1.5, t.cutaway);
        ui.c.text_left("Stop", stop.x + 7.0 + 7.0 + 5.0, hy, theme::LABEL, t.ink);
        if sr.clicked {
            acts.push(Act::Stop);
        }
        let timer = state::elapsed(task.duration());
        let (tw, _) = gfx::measure(&timer, theme::MONO, None);
        ui.c.text_left(&timer, stop.x - 8.0 - tw, hy, theme::MONO, t.ink2);
        let title = gfx::ellipsize(&task.title, theme::HEADLINE, stop.x - 16.0 - tw - card.x - 10.0);
        ui.c.text_left(&title, card.x + 10.0, hy, theme::HEADLINE, t.ink);
        let mut sy = card.y + 10.0 + 22.0 + 8.0;
        if task.steps.len() > 1 {
            let x = card.x + 10.0 + 7.5;
            ui.c.rrect(R::new(x, sy + 12.0, 1.0, steps_h - 24.0), 0.0, t.hairline_strong);
        }
        for s in &task.steps {
            let scy = sy + 12.0;
            ui.c.circle(card.x + 10.0 + 8.0, scy, 8.0, t.surface_sunken);
            comps::step_glyph(ui, card.x + 10.0, scy, s.status, ui.time);
            let strong = matches!(s.status, StepStatus::Active | StepStatus::Waiting);
            let f = if strong { theme::HEADLINE } else { theme::BODY };
            let col = if s.status == StepStatus::Todo { t.ink3 } else { t.ink };
            let right = if s.status == StepStatus::Waiting {
                let secs = m.confirm_until.map(|u| (u - state::now()).max(0.0).ceil() as i64).unwrap_or(0);
                Some((format!("in {secs} s"), t.hold))
            } else if s.total_ms() > 0.0 {
                Some((format!("{:.1} s", s.total_ms() / 1000.0), t.ink3))
            } else {
                None
            };
            let mut rw = 0.0;
            if let Some((txt, c)) = &right {
                rw = gfx::measure(txt, theme::MONO, None).0;
                ui.c.text_left(txt, card.right() - 10.0 - rw, scy, theme::MONO, *c);
            }
            let tx = card.x + 10.0 + 16.0 + 10.0;
            let txt = gfx::ellipsize(&s.text, f, card.right() - 10.0 - rw - 8.0 - tx);
            ui.c.text_left(&txt, tx, scy, f, col);
            sy += 24.0;
        }
        if task.steps.iter().any(|s| s.status == StepStatus::Active) || m.confirm_until.is_some() {
            ui.animate = true;
        }
        y = card.bottom() + 14.0;
        ui.animate = true;
    }

    // Recent.
    comps::hairline(ui, 0.0, y, w);
    y += 14.0;
    if comps::section_header(ui, PAD, y, inner, "Recent", Some("See all")) {
        acts.push(Act::History);
    }
    y += 20.0;
    let recent = m.recent();
    if recent.is_empty() {
        ui.c.text_left("Nothing yet. Ask for something above.", PAD, y + 13.0, theme::CALLOUT, t.ink2);
        y += 26.0;
    } else {
        for r in recent.iter().take(3) {
            let rcy = y + 13.0;
            let st = if r.landed() { StepStatus::Done } else { StepStatus::Failed };
            comps::step_glyph(ui, PAD, rcy, st, ui.time);
            let ago = state::ago(r.started);
            ui.c.text_left(&ago, w - PAD - 34.0 + (34.0 - gfx::measure(&ago, theme::CAPTION, None).0), rcy, theme::CAPTION, t.ink3);
            let dur = state::format_duration(r.duration());
            let (dw, _) = gfx::measure(&dur, theme::MONO, None);
            let dx = w - PAD - 34.0 - 8.0 - dw;
            ui.c.text_left(&dur, dx, rcy, theme::MONO, t.ink3);
            let tx = PAD + 16.0 + 8.0;
            let title = middle_truncate(&r.title, theme::BODY, dx - 8.0 - tx);
            ui.c.text_left(&title, tx, rcy, theme::BODY, t.ink);
            y += 26.0 + 6.0;
        }
        y -= 6.0;
    }
    y += 14.0;

    // Footer: h14 v9.
    comps::hairline(ui, 0.0, y, w);
    y += 9.0;
    let mut fx = PAD;
    if comps::link_button(ui, fx, y, "History") {
        acts.push(Act::History);
    }
    fx += comps::link_width("History") + 14.0;
    if comps::link_button(ui, fx, y, "Settings") {
        acts.push(Act::Settings);
    }
    let qw = comps::link_width("Quit");
    if comps::link_button(ui, w - PAD - qw, y, "Quit") {
        acts.push(Act::Quit);
    }
    y += Font::sans(12.0, 400).line_h() + 9.0;

    if ui.input.keys.contains(&0x1B) {
        acts.push(Act::Close);
    }
    (y.ceil(), acts)
}

fn dot_color(t: &theme::Theme, s: BuddyState) -> Rgba {
    match s {
        BuddyState::Waiting | BuddyState::Paused => t.hold,
        BuddyState::Error => t.cutaway,
        BuddyState::Done => t.landed,
        _ => t.canopy,
    }
}

/// A small macOS-like spinner (ProgressView .controlSize(.small)).
pub fn spinner(ui: &mut Ui, cx: f32, cy: f32) {
    let phase = (ui.time * 1.2).fract() as f32;
    for i in 0..8 {
        let a = i as f32 / 8.0 * std::f32::consts::TAU;
        let k = ((i as f32 / 8.0 - phase).rem_euclid(1.0) * 0.8 + 0.2).min(1.0);
        let (s, c) = a.sin_cos();
        ui.c.line(cx + c * 2.6, cy + s * 2.6, cx + c * 5.2, cy + s * 5.2, ui.t.ink2.a(k), 1.4);
    }
    ui.animate = true;
}

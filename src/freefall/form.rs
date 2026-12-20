//! A SwiftUI `Form` with `.formStyle(.grouped)`: section headers, rounded
//! groups, rows with a label (and a callout under it) and a control on the right.

use super::comps;
use super::gfx::{self, Font, R, Rgba};
use super::state::Mode;
use super::theme;
use super::ui::{Ui, id};
use super::win;
use std::collections::HashMap;

pub enum Ctl {
    Switch(bool),
    /// A pop-up button: current title and the menu's titles.
    Popup(String, Vec<String>, f32),
    Segments(Vec<String>, usize, f32),
    /// value 0..1, ticks, left caption, right caption
    Slider(f32, usize, &'static str, &'static str),
    Stepper(String),
    Button(String),
    /// Plain value text (ink2).
    Value(String),
    Mono(String),
    Keycaps(Vec<String>),
    Status(String, Rgba),
    /// An editable field: key into the field map, width, secure, placeholder, mono.
    Field(&'static str, f32, bool, &'static str, bool),
    /// Field filling the row plus a button: key, placeholder, secure, button title.
    FieldButton(&'static str, &'static str, bool, String),
    ModeSegments(Mode, bool),
    /// A check mark (granted) and a button.
    Check(bool, String),
    /// A callout text row without a label (full width), in a colour.
    Note(String, Rgba),
    /// Big header row: DropMark + title + subtitle.
    About(String, String),
}

pub struct Row {
    pub key: &'static str,
    pub label: String,
    pub sub: Option<String>,
    pub ctl: Ctl,
    pub enabled: bool,
    /// The control sits under the label (segmented pickers with a note).
    pub under: bool,
}

impl Row {
    pub fn new(key: &'static str, label: impl Into<String>, ctl: Ctl) -> Row {
        Row { key, label: label.into(), sub: None, ctl, enabled: true, under: false }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Row {
        self.sub = Some(s.into());
        self
    }
    pub fn enabled(mut self, e: bool) -> Row {
        self.enabled = e;
        self
    }
    pub fn note(text: impl Into<String>) -> Row {
        Row::new("", "", Ctl::Note(text.into(), Rgba::CLEAR))
    }
    pub fn note_color(text: impl Into<String>, c: Rgba) -> Row {
        Row::new("", "", Ctl::Note(text.into(), c))
    }
}

pub struct Section {
    pub header: Option<String>,
    pub rows: Vec<Row>,
}

pub fn section(header: &str, rows: Vec<Row>) -> Section {
    Section { header: if header.is_empty() { None } else { Some(header.into()) }, rows }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Out {
    Toggled(bool),
    Picked(usize),
    Slid(f32),
    Step(i32),
    Clicked(usize),
    Submitted,
    Mode(Mode),
}

const PAD_H: f32 = 10.0;
const PAD_V: f32 = 8.0;

fn ctl_width(ui: &Ui, c: &Ctl) -> f32 {
    match c {
        Ctl::Note(..) | Ctl::About(..) => 0.0,
        Ctl::Switch(_) => 32.0,
        Ctl::Popup(_, _, w) | Ctl::Segments(_, _, w) => *w,
        Ctl::Slider(..) => 150.0 + 2.0 * 50.0,
        Ctl::Stepper(v) => gfx::measure(v, theme::MONO, None).0 + 8.0 + 18.0,
        Ctl::Button(b) => gfx::measure(b, theme::BODY, None).0 + 22.0,
        Ctl::Value(v) => gfx::measure(v, theme::BODY, None).0,
        Ctl::Mono(v) => gfx::measure(v, theme::MONO, None).0,
        Ctl::Keycaps(ks) => ks.iter().map(|k| comps::keycap_width(k) + 6.0).sum(),
        Ctl::Status(s, _) => gfx::measure(s, theme::CAPTION, None).0 + 11.0,
        Ctl::Field(_, w, ..) => *w,
        Ctl::FieldButton(..) => 0.0,
        Ctl::ModeSegments(..) => 320.0,
        Ctl::Check(_, b) => 22.0 + gfx::measure(b, theme::BODY, None).0 + 22.0,
    }
    .max(if ui.t.dark { 0.0 } else { 0.0 })
}

fn row_height(ui: &Ui, row: &Row, w: f32) -> f32 {
    let inner = w - 2.0 * PAD_H;
    match &row.ctl {
        Ctl::Note(t, _) => return gfx::measure(t, theme::CALLOUT, Some(inner)).1 + 2.0 * PAD_V,
        Ctl::About(..) => return 36.0 + 2.0 * PAD_V + 4.0,
        Ctl::FieldButton(..) => return 22.0 + 2.0 * PAD_V,
        _ => {}
    }
    let cw = ctl_width(ui, &row.ctl);
    let label_w = if row.under { inner } else { (inner - cw - 16.0).max(80.0) };
    let mut h = theme::BODY.line_h();
    if let Some(s) = &row.sub {
        h += 2.0 + gfx::measure(s, theme::CALLOUT, Some(label_w)).1;
    }
    if row.under {
        h += 6.0 + 22.0;
    }
    h.max(22.0) + 2.0 * PAD_V
}

/// Lays out and draws `sections` in `area` (scrolling). Returns what changed.
pub fn draw(ui: &mut Ui, area: R, scroll_key: &str, sections: &[Section], fields: &mut HashMap<&'static str, String>) -> Vec<(&'static str, Out)> {
    let t = ui.t;
    let mut outs = vec![];
    let sk = id(scroll_key);
    ui.begin_scroll(sk, area);
    let x = area.x + 20.0;
    let w = area.w - 40.0;
    let mut y = area.y + 6.0;
    for sec in sections {
        if let Some(h) = &sec.header {
            y += 8.0;
            ui.c.text(h, x + 10.0, y, theme::CAPTION, t.ink3, None);
            y += theme::CAPTION.line_h() + 6.0;
        } else {
            y += 10.0;
        }
        let heights: Vec<f32> = sec.rows.iter().map(|r| row_height(ui, r, w)).collect();
        let total: f32 = heights.iter().sum();
        let g = R::new(x, y, w, total);
        ui.c.rrect(g, 8.0, t.group_bg);
        ui.c.rrect_stroke(g, 8.0, t.hairline, 0.5);
        for (i, row) in sec.rows.iter().enumerate() {
            let rh = heights[i];
            let rr = R::new(x, y, w, rh);
            if i > 0 {
                ui.c.rrect(R::new(x + PAD_H, y, w - 2.0 * PAD_H, 0.5), 0.0, t.hairline);
            }
            if let Some(o) = draw_row(ui, rr, row, fields) {
                outs.push((row.key, o));
            }
            y += rh;
        }
        y += 6.0;
    }
    y += 20.0;
    ui.end_scroll(sk, area, y);
    outs
}

fn draw_row(ui: &mut Ui, r: R, row: &Row, fields: &mut HashMap<&'static str, String>) -> Option<Out> {
    let t = ui.t;
    let inner = R::new(r.x + PAD_H, r.y + PAD_V, r.w - 2.0 * PAD_H, r.h - 2.0 * PAD_V);
    let fade = if row.enabled { 1.0 } else { 0.45 };
    let key = id(row.key) ^ id(&row.label);
    match &row.ctl {
        Ctl::Note(text, c) => {
            let col = if c.3 == 0.0 { t.ink2 } else { *c };
            ui.c.text(text, inner.x, inner.y, theme::CALLOUT, col, Some(inner.w));
            return None;
        }
        Ctl::About(title, sub) => {
            comps::drop_mark(ui, inner.x, inner.cy() - 18.0, 36.0);
            ui.c.text(title, inner.x + 48.0, inner.cy() - 19.0, theme::TITLE, t.ink, None);
            ui.c.text(sub, inner.x + 48.0, inner.cy() + 2.0, theme::CALLOUT, t.ink2, None);
            return None;
        }
        Ctl::FieldButton(fk, ph, secure, button) => {
            let bw = gfx::measure(button, theme::BODY, None).0 + 22.0;
            let fr = R::new(inner.x, inner.cy() - 11.0, inner.w - bw - 8.0, 22.0);
            let text = fields.entry(fk).or_default();
            let sub = field(ui, id(fk), fr, text, ph, *secure, false);
            let br = R::new(fr.right() + 8.0, inner.cy() - 11.0, bw, 22.0);
            let enabled = !text.trim().is_empty();
            let c = ui.push_button(key ^ 7, br, button, false);
            if !enabled {
                ui.c.rrect(br, 6.0, t.group_bg.a(0.55));
            }
            return if (c || sub) && enabled { Some(Out::Submitted) } else { None };
        }
        _ => {}
    }
    let cw = ctl_width(ui, &row.ctl);
    let label_w = if row.under { inner.w } else { (inner.w - cw - 16.0).max(80.0) };
    let lh = theme::BODY.line_h();
    let has_sub = row.sub.is_some();
    let label_y = if has_sub || row.under { inner.y } else { inner.cy() - lh / 2.0 };
    ui.c.text(&row.label, inner.x, label_y, theme::BODY, t.ink.a(fade), Some(label_w));
    if let Some(s) = &row.sub {
        ui.c.text(s, inner.x, label_y + lh + 2.0, theme::CALLOUT, t.ink2.a(fade), Some(label_w));
    }
    let (cx, cy) = if row.under { (inner.x, inner.bottom() - 11.0) } else { (inner.right() - cw, inner.cy()) };
    if !row.enabled {
        draw_ctl_disabled(ui, &row.ctl, cx, cy);
        return None;
    }
    match &row.ctl {
        Ctl::Switch(on) => {
            let mut v = *on;
            if ui.canopy_switch(key, cx, cy, &mut v) { Some(Out::Toggled(v)) } else { None }
        }
        Ctl::Popup(cur, opts, w) => {
            let pr = R::new(cx, cy - 11.0, *w, 22.0);
            if ui.popup_button(key, pr, cur) {
                let items: Vec<(u32, &str, bool)> = opts.iter().enumerate().map(|(i, o)| ((i + 1) as u32, o.as_str(), o == cur)).collect();
                let at = popup_at(ui, pr);
                let pick = win::popup_menu(&items, at);
                if pick > 0 {
                    return Some(Out::Picked(pick as usize - 1));
                }
            }
            None
        }
        Ctl::Segments(opts, sel, w) => {
            let labels: Vec<&str> = opts.iter().map(|s| s.as_str()).collect();
            ui.segmented(key, R::new(cx, cy - 11.0, *w, 22.0), &labels, *sel).map(Out::Picked)
        }
        Ctl::Slider(v, ticks, l, rgt) => {
            let lw = gfx::measure(l, theme::CAPTION, None).0;
            let sx = cx + 50.0;
            ui.c.text_left(l, sx - 8.0 - lw, cy, theme::CAPTION, t.ink3);
            ui.c.text_left(rgt, sx + 150.0 + 8.0, cy, theme::CAPTION, t.ink3);
            let mut nv = *v;
            if ui.slider(key, R::new(sx, cy - 10.0, 150.0, 20.0), &mut nv, *ticks) { Some(Out::Slid(nv)) } else { None }
        }
        Ctl::Stepper(v) => {
            let vw = gfx::measure(v, theme::MONO, None).0;
            ui.c.text_left(v, cx, cy, theme::MONO, t.ink2);
            let d = ui.stepper(key, cx + vw + 8.0, cy);
            if d != 0 { Some(Out::Step(d)) } else { None }
        }
        Ctl::Button(b) => {
            let bw = gfx::measure(b, theme::BODY, None).0 + 22.0;
            if ui.push_button(key, R::new(cx, cy - 11.0, bw, 22.0), b, false) { Some(Out::Clicked(0)) } else { None }
        }
        Ctl::Value(v) => {
            ui.c.text_left(v, cx, cy, theme::BODY, t.ink2);
            None
        }
        Ctl::Mono(v) => {
            ui.c.text_left(v, cx, cy, theme::MONO, t.ink2);
            None
        }
        Ctl::Keycaps(ks) => {
            let mut x = cx;
            for k in ks {
                x += comps::keycap(ui, x, cy, k) + 6.0;
            }
            None
        }
        Ctl::Status(s, c) => {
            ui.c.circle(cx + 3.0, cy, 3.0, *c);
            ui.c.text_left(s, cx + 11.0, cy, theme::CAPTION, t.ink2);
            None
        }
        Ctl::Field(fk, w, secure, ph, mono) => {
            let fr = R::new(cx, cy - 11.0, *w, 22.0);
            let text = fields.entry(fk).or_default();
            if field(ui, id(fk), fr, text, ph, *secure, *mono) { Some(Out::Submitted) } else { None }
        }
        Ctl::ModeSegments(m, drive) => comps::mode_segments(ui, R::new(cx, cy - 14.0, 320.0, 28.0), *m, *drive).map(Out::Mode),
        Ctl::Check(ok, b) => {
            if *ok {
                ui.c.circle(cx + 8.0, cy, 7.5, t.landed);
                comps::check(ui, cx + 8.0, cy, 7.0, Rgba::WHITE, 1.5);
            } else {
                ui.c.circle_stroke(cx + 8.0, cy, 7.0, t.ink3, 1.2);
            }
            let bw = gfx::measure(b, theme::BODY, None).0 + 22.0;
            if ui.push_button(key, R::new(cx + 22.0, cy - 11.0, bw, 22.0), b, false) { Some(Out::Clicked(0)) } else { None }
        }
        Ctl::Note(..) | Ctl::About(..) | Ctl::FieldButton(..) => None,
    }
}

fn draw_ctl_disabled(ui: &mut Ui, c: &Ctl, cx: f32, cy: f32) {
    let t = ui.t;
    match c {
        Ctl::Switch(on) => {
            let r = R::new(cx, cy - 9.5, 32.0, 19.0);
            ui.c.rrect(r, 9.5, if *on { t.canopy.a(0.4) } else { t.ink3.a(0.2) });
            ui.c.circle(if *on { cx + 22.5 } else { cx + 9.5 }, cy, 8.5, Rgba::WHITE.a(0.8));
        }
        Ctl::Popup(cur, _, w) => {
            let r = R::new(cx, cy - 11.0, *w, 22.0);
            ui.c.rrect(r, 5.0, t.ink.a(0.05));
            ui.c.text_left(cur, r.x + 8.0, cy, theme::BODY, t.ink3);
        }
        Ctl::Slider(v, ..) => {
            let sx = cx + 50.0;
            ui.c.rrect(R::new(sx, cy - 2.0, 150.0, 4.0), 2.0, t.ink.a(0.08));
            ui.c.circle(sx + 150.0 * v, cy, 9.0, Rgba::WHITE.a(0.7));
        }
        Ctl::Button(b) => {
            let bw = gfx::measure(b, theme::BODY, None).0 + 22.0;
            let r = R::new(cx, cy - 11.0, bw, 22.0);
            ui.c.rrect(r, 6.0, t.ink.a(0.05));
            ui.c.text_center(b, r, theme::BODY, t.ink3);
        }
        _ => {}
    }
}

/// A rounded-border text field (`.textFieldStyle(.roundedBorder)`). Returns Return pressed.
pub fn field(ui: &mut Ui, key: u64, r: R, text: &mut String, placeholder: &str, secure: bool, mono: bool) -> bool {
    let t = ui.t;
    let focused = ui.st.focus == Some(key);
    ui.c.rrect(r, 5.0, if t.dark { Rgba::hexa(0x000000, 0.25) } else { Rgba::WHITE });
    if focused {
        ui.c.rrect_stroke(r.inset(-2.5, -2.5), 7.0, t.canopy.a(0.55), 3.0);
    }
    ui.c.rrect_stroke(r, 5.0, t.hairline_strong, 0.5);
    let f: Font = if mono { theme::MONO } else { theme::BODY };
    let (sub, _) = ui.text_input(key, r.inset(6.0, 0.0), text, placeholder, f, t.ink, secure);
    sub
}

/// Where a pop-up menu opens: under the button, in screen pixels.
fn popup_at(ui: &Ui, r: R) -> (i32, i32) {
    let (x, y) = win::cursor();
    let _ = (ui, r);
    (x, y)
}

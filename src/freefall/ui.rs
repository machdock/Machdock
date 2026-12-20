//! A small immediate-mode layer over the canvas: every input event redraws the
//! window, widgets report clicks and hover, text fields keep their caret.

use super::gfx::{self, Canvas, Font, R, Rgba};
use super::theme::{self, Theme};
use super::win::Meta;
use std::collections::HashMap;

#[derive(Default, Clone)]
pub struct Input {
    pub mouse: Option<(f32, f32)>,
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    pub wheel: f32,
    pub chars: Vec<char>,
    pub keys: Vec<u32>,
}

#[derive(Default)]
pub struct FieldState {
    pub caret: usize,
    pub anchor: usize,
}

#[derive(Default)]
pub struct UiState {
    pub active: Option<u64>,
    pub focus: Option<u64>,
    pub fields: HashMap<u64, FieldState>,
    pub scroll: HashMap<u64, f32>,
    pub content_h: HashMap<u64, f32>,
    /// Set when a focused field should take focus on the next frame.
    pub want_focus: Option<u64>,
}

pub fn id(s: &str) -> u64 {
    // FNV-1a
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[derive(Default, Clone, Copy)]
pub struct Resp {
    pub hover: bool,
    pub held: bool,
    pub clicked: bool,
}

pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub t: Theme,
    pub input: &'a Input,
    pub st: &'a mut UiState,
    pub meta: Meta,
    /// The window wants another frame soon (animation).
    pub animate: bool,
    /// Seconds since the app started (for animations).
    pub time: f64,
    pressed_any: bool,
}

impl<'a> Ui<'a> {
    pub fn new(c: &'a mut Canvas, t: Theme, input: &'a Input, st: &'a mut UiState, time: f64) -> Ui<'a> {
        Ui { c, t, input, st, meta: Meta::default(), animate: false, time, pressed_any: false }
    }

    /// Mouse in content coordinates (after scrolling), if it is inside the clip.
    pub fn mouse(&self) -> Option<(f32, f32)> {
        let (mx, my) = self.input.mouse?;
        if let Some(cl) = self.c.clip_rect()
            && !cl.contains(mx, my)
        {
            return None;
        }
        Some((mx - self.c.off.0, my - self.c.off.1))
    }

    pub fn hovering(&self, r: R) -> bool {
        self.mouse().is_some_and(|(x, y)| r.contains(x, y))
    }

    fn abs(&self, r: R) -> R {
        let a = r.offset(self.c.off.0, self.c.off.1);
        match self.c.clip_rect() {
            Some(cl) => a.intersect(&cl),
            None => a,
        }
    }

    /// A clickable area.
    pub fn area(&mut self, key: u64, r: R) -> Resp {
        let abs = self.abs(r);
        self.meta.no_drag.push(abs);
        let inside = self.hovering(r);
        if self.input.pressed && inside && !self.pressed_any {
            self.st.active = Some(key);
            self.pressed_any = true;
        }
        let mine = self.st.active == Some(key);
        Resp {
            hover: inside && (self.st.active.is_none() || mine),
            held: mine && self.input.held && inside,
            clicked: self.input.released && mine && inside && !self.input.right,
        }
    }

    pub fn ibeam(&mut self, r: R) {
        let a = self.abs(r);
        self.meta.ibeam.push(a);
    }

    pub fn drag_area(&mut self, r: R) {
        self.meta.drag.push(r);
    }

    /// Finishes the frame: releases the active widget after a mouse up, drops focus on clicks elsewhere.
    pub fn finish(mut self) -> (Meta, bool) {
        if self.input.released {
            self.st.active = None;
        }
        if self.input.pressed && !self.pressed_any {
            self.st.focus = None;
        }
        if let Some(f) = self.st.want_focus.take() {
            self.st.focus = Some(f);
        }
        self.meta.scale = self.c.scale;
        (std::mem::take(&mut self.meta), self.animate)
    }

    // -----------------------------------------------------------------------
    // Scrolling
    // -----------------------------------------------------------------------

    /// Starts a vertical scroll area in `r`; returns the scroll offset applied.
    pub fn begin_scroll(&mut self, key: u64, r: R) -> f32 {
        let content = self.st.content_h.get(&key).copied().unwrap_or(r.h);
        let max = (content - r.h).max(0.0);
        let mut s = self.st.scroll.get(&key).copied().unwrap_or(0.0);
        if self.input.wheel != 0.0 && self.hovering(r) {
            s -= self.input.wheel * 48.0;
        }
        s = s.clamp(0.0, max);
        self.st.scroll.insert(key, s);
        self.c.set_clip(Some(r));
        self.c.off.1 -= s;
        s
    }

    /// Ends the scroll area; `bottom` is the y (content coordinates) where the content ended.
    pub fn end_scroll(&mut self, key: u64, r: R, bottom: f32) {
        let s = self.st.scroll.get(&key).copied().unwrap_or(0.0);
        self.c.off.1 += s;
        self.c.set_clip(None);
        let content = bottom - r.y;
        self.st.content_h.insert(key, content);
        // Overlay scroller (only while there is something to scroll).
        if content > r.h + 1.0 {
            let frac = r.h / content;
            let bar_h = (r.h * frac).max(24.0);
            let y = r.y + (r.h - bar_h) * (s / (content - r.h)).clamp(0.0, 1.0);
            if self.hovering(r) {
                self.c.rrect(R::new(r.right() - 7.0, y + 2.0, 5.0, bar_h - 4.0), 2.5, self.t.ink.a(0.28));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Text field
    // -----------------------------------------------------------------------

    /// A single-line text field drawn by the caller's chrome; this handles the
    /// text, caret and keys. Returns (submitted, changed).
    #[allow(clippy::too_many_arguments)]
    pub fn text_input(&mut self, key: u64, r: R, text: &mut String, placeholder: &str, font: Font, color: Rgba, secure: bool) -> (bool, bool) {
        self.ibeam(r);
        let resp = self.area(key, r);
        let focused_before = self.st.focus == Some(key);
        let display: String = if secure { "•".repeat(text.chars().count()) } else { text.clone() };
        if resp.clicked || (self.input.pressed && self.hovering(r)) {
            self.st.focus = Some(key);
            self.pressed_any = true;
            if let Some((mx, _)) = self.mouse() {
                let stops = gfx::caret_stops(&display, font);
                let rel = mx - r.x;
                let best = stops.iter().min_by(|a, b| (a.1 - rel).abs().total_cmp(&(b.1 - rel).abs())).map(|s| s.0).unwrap_or(0);
                let byte = if secure { byte_of_char(text, display[..best].chars().count()) } else { best };
                let fs = self.st.fields.entry(key).or_default();
                fs.caret = byte;
                fs.anchor = byte;
            }
        }
        let focused = self.st.focus == Some(key);
        let mut submitted = false;
        let mut changed = false;
        if focused {
            let fs = self.st.fields.entry(key).or_default();
            fs.caret = fs.caret.min(text.len());
            fs.anchor = fs.anchor.min(text.len());
            if !focused_before && fs.caret == 0 && fs.anchor == 0 {
                fs.caret = text.len();
                fs.anchor = text.len();
            }
            let sel = |fs: &FieldState| (fs.caret.min(fs.anchor), fs.caret.max(fs.anchor));
            for &ch in &self.input.chars {
                match ch {
                    '\r' | '\n' => submitted = true,
                    '\u{8}' => {
                        let (a, b) = sel(fs);
                        if a != b {
                            text.replace_range(a..b, "");
                            fs.caret = a;
                        } else if fs.caret > 0 {
                            let p = prev_boundary(text, fs.caret);
                            text.replace_range(p..fs.caret, "");
                            fs.caret = p;
                        }
                        fs.anchor = fs.caret;
                        changed = true;
                    }
                    '\u{1}' => {
                        fs.anchor = 0;
                        fs.caret = text.len();
                    }
                    '\u{3}' | '\u{18}' => {
                        let (a, b) = sel(fs);
                        if a != b && !secure {
                            super::sys::set_text(&text[a..b]);
                            if ch == '\u{18}' {
                                text.replace_range(a..b, "");
                                fs.caret = a;
                                fs.anchor = a;
                                changed = true;
                            }
                        }
                    }
                    '\u{16}' => {
                        if let Some(p) = super::sys::get_text() {
                            let p: String = p.chars().filter(|c| !c.is_control()).collect();
                            let (a, b) = sel(fs);
                            text.replace_range(a..b, &p);
                            fs.caret = a + p.len();
                            fs.anchor = fs.caret;
                            changed = true;
                        }
                    }
                    '\u{1b}' | '\t' => {}
                    c if !c.is_control() => {
                        let (a, b) = sel(fs);
                        let mut buf = [0u8; 4];
                        let s = c.encode_utf8(&mut buf);
                        text.replace_range(a..b, s);
                        fs.caret = a + s.len();
                        fs.anchor = fs.caret;
                        changed = true;
                    }
                    _ => {}
                }
            }
            let shift = super::sys::shift();
            for &k in &self.input.keys {
                match k {
                    0x25 => fs.caret = prev_boundary(text, fs.caret),
                    0x27 => fs.caret = next_boundary(text, fs.caret),
                    0x24 => fs.caret = 0,
                    0x23 => fs.caret = text.len(),
                    0x2E => {
                        let (a, b) = sel(fs);
                        if a != b {
                            text.replace_range(a..b, "");
                            fs.caret = a;
                        } else if fs.caret < text.len() {
                            let n = next_boundary(text, fs.caret);
                            text.replace_range(fs.caret..n, "");
                        }
                        changed = true;
                        fs.anchor = fs.caret;
                        continue;
                    }
                    _ => continue,
                }
                if !shift {
                    fs.anchor = fs.caret;
                }
            }
        }
        // Draw text, selection and caret.
        let display: String = if secure { "•".repeat(text.chars().count()) } else { text.clone() };
        let (_, th) = gfx::measure(if display.is_empty() { "Ag" } else { &display }, font, None);
        let ty = r.cy() - th / 2.0;
        let old_clip = self.c.clip_rect();
        let clip = match old_clip {
            Some(c) => r.offset(self.c.off.0, self.c.off.1).intersect(&c),
            None => r.offset(self.c.off.0, self.c.off.1),
        };
        let off = self.c.off;
        self.c.off = (0.0, 0.0);
        self.c.set_clip(Some(clip));
        self.c.off = off;
        // Keep the caret visible: scroll the text left when it is too long.
        let stops = gfx::caret_stops(&display, font);
        let (caret, anchor) = self.st.fields.get(&key).map(|f| (f.caret, f.anchor)).unwrap_or((text.len(), text.len()));
        let to_disp = |b: usize| -> usize {
            if secure { "•".len() * text[..b.min(text.len())].chars().count() } else { b }
        };
        let x_of = |b: usize| stops.iter().find(|s| s.0 >= to_disp(b)).map(|s| s.1).unwrap_or_else(|| stops.last().map(|s| s.1).unwrap_or(0.0));
        let cx = x_of(caret);
        let shift_x = if focused { (cx - r.w + 4.0).max(0.0) } else { 0.0 };
        if display.is_empty() {
            self.c.text(placeholder, r.x, ty, font, self.t.ink3, None);
        } else {
            if focused && caret != anchor {
                let (a, b) = (x_of(caret.min(anchor)), x_of(caret.max(anchor)));
                self.c.rrect(R::new(r.x + a - shift_x, ty, b - a, th), 2.0, self.t.sky.a(0.35));
            }
            self.c.text(&display, r.x - shift_x, ty, font, color, None);
        }
        if focused {
            let blink = ((self.time * 1.0).fract() < 0.55) as u8 as f32;
            self.c.rrect(R::new(r.x + cx - shift_x, ty + 1.0, 1.5, th - 2.0), 0.5, self.t.canopy.a(blink.max(0.0)));
            self.animate = true;
        }
        self.c.off = (0.0, 0.0);
        self.c.set_clip(old_clip);
        self.c.off = off;
        (submitted, changed)
    }

    // -----------------------------------------------------------------------
    // Generic controls in the macOS look
    // -----------------------------------------------------------------------

    /// Freefall's CanopySwitch (Components.swift): 32×19 capsule, 17 pt knob.
    pub fn canopy_switch(&mut self, key: u64, x: f32, cy: f32, on: &mut bool) -> bool {
        let r = R::new(x, cy - 9.5, 32.0, 19.0);
        let resp = self.area(key, r);
        if resp.clicked {
            *on = !*on;
        }
        let track = if *on { self.t.canopy } else { self.t.ink3.a(0.35) };
        self.c.rrect(r, 9.5, track);
        let kx = if *on { x + 32.0 - 9.5 } else { x + 9.5 };
        if let Some(p) = gfx::circle_path(kx, cy, 8.5) {
            self.c.shadow(&p, Rgba::hexa(0x000000, 0.18), 1.5, 0.0, 1.0);
        }
        self.c.circle(kx, cy, 8.5, Rgba::WHITE);
        resp.clicked
    }

    /// A macOS pop-up button (bordered, chevrons on the right). Returns true when clicked.
    pub fn popup_button(&mut self, key: u64, r: R, label: &str) -> bool {
        let resp = self.area(key, r);
        let bg = if self.t.dark { Rgba::hexa(0xFFFFFF, if resp.held { 0.22 } else { 0.14 }) } else { Rgba::hexa(0xFFFFFF, if resp.held { 0.8 } else { 1.0 }) };
        if !self.t.dark {
            self.c.shadow_rrect(r, 5.0, Rgba::hexa(0x000000, 0.12), 1.0, 0.0, 0.5);
        }
        self.c.rrect(r, 5.0, bg);
        self.c.rrect_stroke(r, 5.0, self.t.hairline, 0.5);
        let f = theme::BODY;
        let txt = gfx::ellipsize(label, f, r.w - 30.0);
        self.c.text_left(&txt, r.x + 8.0, r.cy(), f, self.t.ink);
        // the blue chevron cap
        let cap = R::new(r.right() - 18.0, r.y + 3.0, 15.0, r.h - 6.0);
        self.c.rrect(cap, 4.0, self.t.canopy);
        self.c.icon(super::theme::icon::UPDOWN, cap.cx(), cap.cy(), 8.0, Rgba::WHITE);
        resp.clicked
    }

    /// A plain macOS push button.
    pub fn push_button(&mut self, key: u64, r: R, label: &str, primary: bool) -> bool {
        let resp = self.area(key, r);
        if primary {
            self.c.gradient_rrect(r, 6.0, (0.0, r.y), (0.0, r.bottom()), &[(0.0, self.t.canopy_hi), (1.0, self.t.canopy)]);
            if resp.held {
                self.c.rrect(r, 6.0, Rgba::hexa(0x000000, 0.12));
            }
            self.c.text_center(label, r, theme::BODY, Rgba::WHITE);
        } else {
            let bg = if self.t.dark { Rgba::hexa(0xFFFFFF, if resp.held { 0.24 } else { 0.15 }) } else { Rgba::hexa(0xFFFFFF, if resp.held { 0.75 } else { 1.0 }) };
            if !self.t.dark {
                self.c.shadow_rrect(r, 6.0, Rgba::hexa(0x000000, 0.12), 1.0, 0.0, 0.5);
            }
            self.c.rrect(r, 6.0, bg);
            self.c.rrect_stroke(r, 6.0, self.t.hairline, 0.5);
            self.c.text_center(label, r, theme::BODY, self.t.ink);
        }
        resp.clicked
    }

    /// A slider from 0..1; returns true while it changes.
    pub fn slider(&mut self, key: u64, r: R, v: &mut f32, ticks: usize) -> bool {
        let resp = self.area(key, r.inset(-6.0, -6.0));
        let mut changed = false;
        if self.st.active == Some(key) && self.input.held {
            if let Some((mx, _)) = self.mouse() {
                let mut nv = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                if ticks > 1 {
                    let n = (ticks - 1) as f32;
                    nv = (nv * n).round() / n;
                }
                if (nv - *v).abs() > 1e-4 {
                    *v = nv;
                    changed = true;
                }
            }
        }
        let _ = resp;
        let cy = r.cy();
        self.c.rrect(R::new(r.x, cy - 2.0, r.w, 4.0), 2.0, self.t.ink.a(0.12));
        self.c.rrect(R::new(r.x, cy - 2.0, r.w * *v, 4.0), 2.0, self.t.canopy);
        if ticks > 1 {
            for i in 0..ticks {
                let x = r.x + r.w * i as f32 / (ticks - 1) as f32;
                self.c.rrect(R::new(x - 1.0, cy + 6.0, 2.0, 5.0), 1.0, self.t.ink3.a(0.6));
            }
        }
        let kx = r.x + r.w * *v;
        if let Some(p) = gfx::circle_path(kx, cy, 9.0) {
            self.c.shadow(&p, Rgba::hexa(0x000000, 0.25), 2.0, 0.0, 0.5);
        }
        self.c.circle(kx, cy, 9.0, Rgba::WHITE);
        self.c.circle_stroke(kx, cy, 9.0, self.t.hairline, 0.5);
        changed
    }

    /// A macOS stepper (− / +). Returns -1, 0 or +1.
    pub fn stepper(&mut self, key: u64, x: f32, cy: f32) -> i32 {
        let r = R::new(x, cy - 11.0, 18.0, 22.0);
        let up = self.area(key ^ 1, R::new(r.x, r.y, r.w, r.h / 2.0));
        let down = self.area(key ^ 2, R::new(r.x, r.cy(), r.w, r.h / 2.0));
        let bg = if self.t.dark { Rgba::hexa(0xFFFFFF, 0.14) } else { Rgba::WHITE };
        if !self.t.dark {
            self.c.shadow_rrect(r, 5.0, Rgba::hexa(0x000000, 0.12), 1.0, 0.0, 0.5);
        }
        self.c.rrect(r, 5.0, bg);
        self.c.rrect_stroke(r, 5.0, self.t.hairline, 0.5);
        self.c.icon(super::theme::icon::CHEVRON_UP, r.cx(), r.y + 5.5, 7.0, self.t.ink2);
        self.c.icon(super::theme::icon::CHEVRON_DOWN, r.cx(), r.bottom() - 5.5, 7.0, self.t.ink2);
        if up.clicked {
            1
        } else if down.clicked {
            -1
        } else {
            0
        }
    }

    /// A macOS segmented picker; returns the clicked index.
    pub fn segmented(&mut self, key: u64, r: R, labels: &[&str], sel: usize) -> Option<usize> {
        let mut out = None;
        let bg = if self.t.dark { Rgba::hexa(0xFFFFFF, 0.10) } else { Rgba::hexa(0x000000, 0.06) };
        self.c.rrect(r, 6.0, bg);
        let w = r.w / labels.len() as f32;
        for (i, l) in labels.iter().enumerate() {
            let cell = R::new(r.x + w * i as f32, r.y, w, r.h);
            let resp = self.area(key.wrapping_add(i as u64 + 1), cell);
            if i == sel {
                let s = cell.inset(2.0, 2.0);
                let c = if self.t.dark { Rgba::hexa(0xFFFFFF, 0.22) } else { Rgba::WHITE };
                self.c.shadow_rrect(s, 5.0, Rgba::hexa(0x000000, 0.12), 1.0, 0.0, 0.5);
                self.c.rrect(s, 5.0, c);
            } else if i + 1 != sel && i + 1 < labels.len() {
                self.c.line(cell.right(), cell.y + 5.0, cell.right(), cell.bottom() - 5.0, self.t.hairline_strong, 1.0);
            }
            self.c.text_center(l, cell, if i == sel { Font::sans(12.0, 600) } else { theme::CALLOUT }, self.t.ink);
            if resp.clicked {
                out = Some(i);
            }
        }
        out
    }
}

fn prev_boundary(s: &str, i: usize) -> usize {
    let mut j = i.min(s.len());
    while j > 0 {
        j -= 1;
        if s.is_char_boundary(j) {
            return j;
        }
    }
    0
}

fn next_boundary(s: &str, i: usize) -> usize {
    let mut j = i;
    while j < s.len() {
        j += 1;
        if s.is_char_boundary(j) {
            return j;
        }
    }
    s.len()
}

fn byte_of_char(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map(|(b, _)| b).unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries_respect_utf8() {
        let s = "aä€";
        assert_eq!(next_boundary(s, 1), 3);
        assert_eq!(prev_boundary(s, 6), 3);
        assert_eq!(byte_of_char(s, 2), 3);
        assert_ne!(id("a"), id("b"));
    }
}

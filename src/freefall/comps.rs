//! Freefall's shared components (app/Sources/FreefallApp/Components.swift and
//! the window chrome of a macOS titled window), drawn with the canvas.

use super::gfx::{self, Font, R, Rgba};
use super::state::{Mode, StepStatus};
use super::theme::{self, icon};
use super::ui::{Ui, id};

/// DropMark: the Drop shape filled with the body gradient, white highlight and rim.
pub fn drop_mark(ui: &mut Ui, x: f32, y: f32, size: f32) {
    let t = ui.t;
    if let Some(p) = gfx::drop_path(x, y, size) {
        ui.c.gradient_path(&p, (x, y), (x + size, y + size), &[(0.0, t.canopy_hi), (0.5, t.canopy), (1.0, t.canopy_deep)]);
        let k = size / 28.0;
        // highlight ellipse 9×6 rotated −45° at (12.5, 12.5)
        let mut pb = tiny_skia::PathBuilder::new();
        let (cx, cy) = (x + 12.5 * k, y + 12.5 * k);
        let (a, b) = (4.5 * k, 3.0 * k);
        let rot = -std::f32::consts::FRAC_PI_4;
        for i in 0..=32 {
            let th = i as f32 / 32.0 * std::f32::consts::TAU;
            let (ex, ey) = (a * th.cos(), b * th.sin());
            let (rx, ry) = (ex * rot.cos() - ey * rot.sin(), ex * rot.sin() + ey * rot.cos());
            if i == 0 {
                pb.move_to(cx + rx, cy + ry);
            } else {
                pb.line_to(cx + rx, cy + ry);
            }
        }
        pb.close();
        if let Some(hp) = pb.finish() {
            ui.c.fill_path(&hp, Rgba::WHITE.a(0.35));
        }
        ui.c.stroke_path(&p, Rgba::WHITE.a(0.95), (1.6 * k).max(0.8));
    }
}

/// Keycap: mono 11, ink2, h20, r5, surface, hairlineStrong 0.5.
pub fn keycap(ui: &mut Ui, x: f32, cy: f32, text: &str) -> f32 {
    let f = theme::MONO;
    let (w, _) = gfx::measure(text, f, None);
    let r = R::new(x, cy - 10.0, w + 12.0, 20.0);
    ui.c.rrect(r, 5.0, ui.t.surface);
    ui.c.rrect_stroke(r, 5.0, ui.t.hairline_strong, 0.5);
    ui.c.text_center(text, r, f, ui.t.ink2);
    r.w
}

pub fn keycap_width(text: &str) -> f32 {
    gfx::measure(text, theme::MONO, None).0 + 12.0
}

/// ModeSegments: Dry-run | Background | Drive | Guide (InputMode.allCases).
pub fn mode_segments(ui: &mut Ui, r: R, mode: Mode, drive_allowed: bool) -> Option<Mode> {
    let t = ui.t;
    ui.c.rrect(r, 9.0, t.surface_sunken);
    let modes = [Mode::DryRun, Mode::Background, Mode::Drive, Mode::Guide];
    let inner = r.inset(2.0, 2.0);
    let w = (inner.w - 6.0) / 4.0;
    let mut out = None;
    for (i, m) in modes.iter().enumerate() {
        let cell = R::new(inner.x + i as f32 * (w + 2.0), inner.y, w, inner.h);
        let sel = *m == mode;
        let disabled = *m == Mode::Drive && !drive_allowed;
        let resp = ui.area(id("modeseg") ^ i as u64, cell);
        if sel {
            ui.c.shadow_rrect(cell, 7.0, Rgba::hexa(0x000000, 0.08), 1.5, 0.0, 1.0);
            ui.c.rrect(cell, 7.0, t.surface);
        } else if resp.hover && !disabled {
            ui.c.rrect(cell, 7.0, t.ink.a(0.04));
        }
        let f = if sel { Font::sans(12.0, 600) } else { Font::sans(12.0, 400) };
        let c = if disabled { t.ink3 } else { t.ink };
        ui.c.text_center(m.title(), cell, f, c);
        if resp.clicked && !disabled {
            out = Some(*m);
        }
    }
    out
}

/// StepGlyph (16 pt).
pub fn step_glyph(ui: &mut Ui, x: f32, cy: f32, status: StepStatus, time: f64) {
    let t = ui.t;
    let (cx, r) = (x + 8.0, 8.0);
    match status {
        StepStatus::Done => {
            ui.c.circle(cx, cy, r, t.canopy_soft);
            check(ui, cx, cy, 7.5, t.canopy, 1.6);
        }
        StepStatus::Active => {
            ui.c.circle(cx, cy, r, t.canopy_soft);
            let k = 0.5 + 0.5 * (4.0 * time).cos() as f32;
            ui.c.circle(cx, cy, 3.0 * (0.8 + 0.2 * k), t.canopy.a(0.6 + 0.4 * k));
            ui.animate = true;
        }
        StepStatus::Waiting => ui.c.circle_stroke(cx, cy, r - 3.0, t.hold, 2.0),
        StepStatus::Todo => ui.c.circle_stroke(cx, cy, r - 2.0, t.ink3, 1.0),
        StepStatus::Failed => {
            ui.c.circle(cx, cy, r, t.cutaway.a(0.14));
            let d = 2.6;
            ui.c.line(cx - d, cy - d, cx + d, cy + d, t.cutaway, 1.5);
            ui.c.line(cx + d, cy - d, cx - d, cy + d, t.cutaway, 1.5);
        }
    }
}

/// A checkmark drawn as a path (SF "checkmark" look), `size` wide.
pub fn check(ui: &mut Ui, cx: f32, cy: f32, size: f32, c: Rgba, width: f32) {
    let s = size / 2.0;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(cx - s * 0.85, cy + s * 0.05);
    pb.line_to(cx - s * 0.25, cy + s * 0.62);
    pb.line_to(cx + s * 0.9, cy - s * 0.62);
    if let Some(p) = pb.finish() {
        ui.c.stroke_path(&p, c, width);
    }
}

/// SectionHeader: caption ink3, optional trailing link. Returns the link's click.
pub fn section_header(ui: &mut Ui, x: f32, y: f32, w: f32, text: &str, trailing: Option<&str>) -> bool {
    ui.c.text(text, x, y, theme::CAPTION, ui.t.ink3, None);
    if let Some(l) = trailing {
        let (lw, _) = gfx::measure(l, theme::CALLOUT, None);
        return link_button(ui, x + w - lw, y - 1.0, l);
    }
    false
}

/// LinkButton: callout ink2 (canopy on hover).
pub fn link_button(ui: &mut Ui, x: f32, y: f32, text: &str) -> bool {
    let (w, h) = gfx::measure(text, theme::CALLOUT, None);
    let r = R::new(x - 2.0, y - 2.0, w + 4.0, h + 4.0);
    let resp = ui.area(id(text) ^ ((x as u64) << 20) ^ (y as u64), r);
    let c = if resp.held { ui.t.ink } else if resp.hover { ui.t.ink } else { ui.t.ink2 };
    ui.c.text(text, x, y, theme::CALLOUT, c, None);
    resp.clicked
}

pub fn link_width(text: &str) -> f32 {
    gfx::measure(text, theme::CALLOUT, None).0
}

/// PrimaryButton: 12.5 semibold white, padding 12, h28, r7, canopy gradient and glow.
pub fn primary_button(ui: &mut Ui, x: f32, y: f32, text: &str) -> (bool, f32) {
    let f = Font::sans(12.5, 600);
    let (w, _) = gfx::measure(text, f, None);
    let r = R::new(x, y, w + 24.0, 28.0);
    let resp = ui.area(id(text) ^ 0x5151, r);
    let t = ui.t;
    ui.c.shadow_rrect(r, 7.0, t.canopy.a(0.35), 4.0, 0.0, 2.0);
    ui.c.gradient_rrect(r, 7.0, (r.x, r.y), (r.x, r.bottom()), &[(0.0, t.canopy_hi), (1.0, t.canopy)]);
    if resp.held {
        ui.c.rrect(r, 7.0, Rgba::hexa(0x000000, 0.10));
    }
    ui.c.text_center(text, r, f, Rgba::WHITE);
    (resp.clicked, r.w)
}

/// SecondaryButton: 12.5 medium ink, surface, hairlineStrong.
pub fn secondary_button(ui: &mut Ui, x: f32, y: f32, text: &str) -> (bool, f32) {
    let f = Font::sans(12.5, 500);
    let (w, _) = gfx::measure(text, f, None);
    let r = R::new(x, y, w + 24.0, 28.0);
    let resp = ui.area(id(text) ^ 0x5252 ^ ((x as u64) << 8), r);
    let t = ui.t;
    ui.c.rrect(r, 7.0, if resp.held { t.surface.mix(t.ink, 0.06) } else { t.surface });
    ui.c.rrect_stroke(r, 7.0, t.hairline_strong, 0.5);
    ui.c.text_center(text, r, f, t.ink);
    (resp.clicked, r.w)
}

pub fn status_dot(ui: &mut Ui, cx: f32, cy: f32, c: Rgba) {
    ui.c.circle(cx, cy, 3.0, c);
}

// ---------------------------------------------------------------------------
// Window chrome
// ---------------------------------------------------------------------------

/// Shadow margin around titled windows and popovers (points).
pub const MARGIN: f32 = 40.0;
/// Corner radius of titled windows (macOS 26 window corners).
pub const WINDOW_RADIUS: f32 = 16.0;

/// Draws the frame of a macOS window: soft shadow, background, hairline rim.
pub fn window_frame(ui: &mut Ui, r: R, radius: f32, bg: Rgba) {
    let t = ui.t;
    ui.c.shadow_rrect(r, radius, Rgba::hexa(0x000000, if t.dark { 0.55 } else { 0.28 }), 26.0, 0.0, 12.0);
    ui.c.shadow_rrect(r, radius, Rgba::hexa(0x000000, if t.dark { 0.4 } else { 0.10 }), 2.0, 0.0, 0.5);
    ui.c.rrect(r, radius, bg);
}

pub fn window_rim(ui: &mut Ui, r: R, radius: f32) {
    let t = ui.t;
    if t.dark {
        ui.c.rrect_stroke(r, radius, Rgba::hexa(0x000000, 0.9), 1.0);
        ui.c.rrect_stroke(r.inset(1.0, 1.0), radius - 1.0, Rgba::hexa(0xFFFFFF, 0.12), 0.5);
    } else {
        ui.c.rrect_stroke(r, radius, Rgba::hexa(0x000000, 0.18), 0.5);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Close,
    Minimize,
}

/// Traffic lights with their first centre at (x, cy). `zoom` false draws it disabled.
pub fn traffic_lights(ui: &mut Ui, x: f32, cy: f32, active: bool, zoom: bool) -> Option<Light> {
    let group = R::new(x - 8.0, cy - 8.0, 56.0, 16.0);
    let hover = ui.hovering(group);
    let mut out = None;
    let colors = [(0xFF5F57u32, 0xE0443Eu32), (0xFEBC2E, 0xDEA123), (0x28C840, 0x1AAB29)];
    for i in 0..3 {
        let cx = x + i as f32 * 20.0;
        let r = R::new(cx - 7.0, cy - 7.0, 14.0, 14.0);
        let resp = ui.area(id("light") ^ i as u64, r);
        let enabled = i < 2 || zoom;
        let (fill, rim) = if !active || !enabled {
            if ui.t.dark { (0x4A4A4C, 0x3E3E40) } else { (0xDCDCDC, 0xC8C8C8) }
        } else {
            colors[i]
        };
        let mut f = Rgba::hex(fill);
        if resp.held && enabled {
            f = f.mix(Rgba::BLACK, 0.18);
        }
        ui.c.circle(cx, cy, 6.0, f);
        ui.c.circle_stroke(cx, cy, 5.75, Rgba::hex(rim), 0.5);
        if hover && enabled {
            let g = Rgba::hexa(0x000000, 0.55);
            match i {
                0 => {
                    ui.c.line(cx - 2.4, cy - 2.4, cx + 2.4, cy + 2.4, g, 1.1);
                    ui.c.line(cx + 2.4, cy - 2.4, cx - 2.4, cy + 2.4, g, 1.1);
                }
                1 => ui.c.line(cx - 3.0, cy, cx + 3.0, cy, g, 1.2),
                _ => {
                    ui.c.line(cx - 3.0, cy, cx + 3.0, cy, g, 1.1);
                    ui.c.line(cx, cy - 3.0, cx, cy + 3.0, g, 1.1);
                }
            }
        }
        if resp.clicked && enabled {
            out = match i {
                0 => Some(Light::Close),
                1 => Some(Light::Minimize),
                _ => None,
            };
        }
    }
    out
}

/// A rounded icon tile (Settings sidebar): SF-like glyph in white on a colour.
pub fn icon_tile(ui: &mut Ui, x: f32, cy: f32, glyph: char, c: Rgba) {
    let r = R::new(x, cy - 10.0, 20.0, 20.0);
    ui.c.rrect(r, 5.0, c.a(0.85));
    ui.c.icon(glyph, r.cx(), r.cy(), 10.5, Rgba::WHITE);
}

/// A gear drawn with the icon font, 13 pt in a 24 box. Returns click.
pub fn gear_button(ui: &mut Ui, r: R) -> bool {
    let resp = ui.area(id("gear"), r);
    if resp.hover {
        ui.c.rrect(r, 6.0, ui.t.ink.a(0.06));
    }
    ui.c.icon(icon::GEAR, r.cx(), r.cy(), 13.0, ui.t.ink2);
    resp.clicked
}

pub fn hairline(ui: &mut Ui, x: f32, y: f32, w: f32) {
    ui.c.rrect(R::new(x, y, w, 0.5), 0.0, ui.t.hairline);
}

/// Cuts `text` so that it wraps into at most `lines` lines of width `w`, ending in "…".
pub fn clamp_lines(text: &str, font: Font, w: f32, lines: usize) -> String {
    let max_h = font.line_h() * lines as f32 + 1.0;
    if gfx::measure(text, font, Some(w)).1 <= max_h {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if gfx::measure(&s, font, Some(w)).1 <= max_h { lo = mid } else { hi = mid }
    }
    let mut s: String = chars[..lo].iter().collect();
    // Prefer to break at a word.
    if let Some(i) = s.rfind(' ')
        && i > s.len() / 2
    {
        s.truncate(i);
    }
    s.trim_end().to_string() + "…"
}

/// Truncates in the middle ("Search the dir…for Jev"), like `.truncationMode(.middle)`.
pub fn middle_truncate(text: &str, font: Font, w: f32) -> String {
    if gfx::measure(text, font, None).0 <= w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut keep = chars.len();
    while keep > 2 {
        keep -= 1;
        let head = keep.div_ceil(2);
        let tail = keep / 2;
        let s: String = chars[..head].iter().collect::<String>() + "…" + &chars[chars.len() - tail..].iter().collect::<String>();
        if gfx::measure(&s, font, None).0 <= w {
            return s;
        }
    }
    "…".into()
}

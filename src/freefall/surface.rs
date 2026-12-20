//! A layered window with its immediate-mode state: input, focus, scrolling.

use super::gfx::{Canvas, R};
use super::theme::Theme;
use super::ui::{Input, Ui, UiState};
use super::win::{self, Hw, Kind};

pub struct Surface {
    pub hw: Hw,
    /// Content size in points.
    pub w: f32,
    pub h: f32,
    /// Shadow margin around the content, points.
    pub margin: f32,
    pub st: UiState,
    pub input: Input,
    pub animate: bool,
    /// Physical position of the bitmap's top-left corner.
    pub pos: (i32, i32),
    pub active: bool,
    pub dirty: bool,
    /// Shown at least once (its position can be read back from the window).
    pub placed: bool,
}

impl Surface {
    pub fn new(kind: Kind, title: &str, w: f32, h: f32, margin: f32) -> Surface {
        let hw = win::create(kind, title, 0, 0, 10, 10);
        Surface { hw, w, h, margin, st: UiState::default(), input: Input::default(), animate: false, pos: (0, 0), active: false, dirty: true, placed: false }
    }

    pub fn scale(&self) -> f32 {
        let s = win::dpi_scale(self.hw);
        if s > 0.0 { s } else { 1.0 }
    }

    /// Centres the content on the monitor under the cursor.
    pub fn center_on_screen(&mut self) {
        let (cx, cy) = win::cursor();
        let wa = win::work_area_at(cx, cy);
        let s = win::scale_at(cx, cy);
        let bw = ((self.w + 2.0 * self.margin) * s) as i32;
        let bh = ((self.h + 2.0 * self.margin) * s) as i32;
        let x = wa.left + ((wa.right - wa.left) - bw) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - bh) / 2 - (20.0 * s) as i32;
        self.pos = (x, y.max(wa.top - (self.margin * s) as i32));
    }

    /// Places the content's top-left corner at a physical point.
    pub fn place_content(&mut self, x: i32, y: i32) {
        let s = win::scale_at(x, y);
        self.pos = (x - (self.margin * s) as i32, y - (self.margin * s) as i32);
    }

    /// Feeds a window event into the input state. Returns true if it was for this window.
    pub fn feed(&mut self, ev: &win::Ev) -> bool {
        use win::Ev::*;
        let m = self.margin;
        match *ev {
            Move(h, x, y) if h == self.hw => self.input.mouse = Some((x + m, y + m)),
            Down(h, x, y, right) if h == self.hw => {
                self.input.mouse = Some((x + m, y + m));
                self.input.held = true;
                self.input.pressed = true;
                self.input.right = right;
            }
            Up(h, x, y, right) if h == self.hw => {
                self.input.mouse = Some((x + m, y + m));
                self.input.held = false;
                self.input.released = true;
                self.input.right = right;
            }
            Wheel(h, d) if h == self.hw => self.input.wheel += d,
            Leave(h) if h == self.hw => {
                if !self.input.held {
                    self.input.mouse = None;
                }
            }
            Char(h, c) if h == self.hw => self.input.chars.push(c),
            Key(h, vk, true) if h == self.hw => self.input.keys.push(vk),
            Activate(h, a) if h == self.hw => self.active = a,
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// Draws one frame with `f` and pushes it to the window.
    pub fn render<T>(&mut self, theme: &Theme, time: f64, f: impl FnOnce(&mut Ui) -> T) -> T {
        let s = self.scale();
        let m = self.margin;
        let mut canvas = Canvas::new(self.w + 2.0 * m, self.h + 2.0 * m, s);
        canvas.off = (m, m);
        let input = std::mem::take(&mut self.input);
        let out;
        let (mut meta, animate) = {
            let mut ui = Ui::new(&mut canvas, *theme, &input, &mut self.st, time);
            out = f(&mut ui);
            ui.finish()
        };
        // Areas were recorded in bitmap coordinates; the window procedure works in content points.
        for r in meta.no_drag.iter_mut().chain(meta.ibeam.iter_mut()) {
            *r = r.offset(-m, -m);
        }
        meta.margin = m;
        meta.scale = s;
        meta.content = R::new(0.0, 0.0, self.w, self.h);
        win::set_meta(self.hw, meta);
        win::present(self.hw, &canvas, self.pos.0, self.pos.1);
        // Keep the pointer position and button state, drop one-shot input.
        self.input = Input { mouse: input.mouse, held: input.held, ..Default::default() };
        self.animate = animate;
        self.dirty = false;
        out
    }

    pub fn visible(&self) -> bool {
        win::is_visible(self.hw)
    }

    pub fn show(&mut self, activate: bool) {
        self.placed = true;
        win::show(self.hw, activate);
    }

    pub fn hide(&self) {
        win::hide(self.hw);
    }

    pub fn destroy(&self) {
        win::destroy(self.hw);
    }
}

/// Window positions follow the pointer's position after a title-bar drag; this
/// reads it back so the next frame lands at the same place.
pub fn sync_pos(s: &mut Surface) {
    if !s.placed || !s.visible() {
        return;
    }
    let r = win::window_rect(s.hw);
    if r.right > r.left {
        s.pos = (r.left, r.top);
    }
}


//! "What Freefall sends" (ShareView.swift DisclosureView): a titled 480×250
//! window asking for consent before the first connection.

use super::comps::{self, Light};
use super::gfx::{self, R};
use super::model::Model;
use super::state;
use super::theme;
use super::ui::{Ui, id};

pub const W: f32 = 480.0;
/// Content height plus the 28 pt title bar.
pub const H: f32 = 250.0 + TITLEBAR;
const TITLEBAR: f32 = 28.0;

pub enum Act {
    Close,
    Minimize,
    Accept,
    Changed,
}

pub fn draw(ui: &mut Ui, m: &mut Model, active: bool) -> Vec<Act> {
    let t = ui.t;
    let mut acts = vec![];
    let win = R::new(0.0, 0.0, W, H);
    comps::window_frame(ui, win, comps::WINDOW_RADIUS, t.surface);
    // Title bar (titled window): bar background, centred title, hairline.
    ui.c.set_clip(Some(R::new(0.0, 0.0, W, TITLEBAR)));
    ui.c.rrect(R::new(0.0, 0.0, W, TITLEBAR + 20.0), comps::WINDOW_RADIUS, t.window_bg);
    ui.c.set_clip(None);
    ui.c.rrect(R::new(0.0, TITLEBAR - 0.5, W, 0.5), 0.0, t.hairline);
    ui.c.text_center("What Freefall sends", R::new(0.0, 0.0, W, TITLEBAR), theme::HEADLINE, if active { t.ink } else { t.ink3 });
    ui.drag_area(R::new(0.0, 0.0, W, TITLEBAR));

    let x = 28.0;
    let w = W - 56.0;
    let mut y = TITLEBAR + 28.0;
    comps::drop_mark(ui, x, y, 28.0);
    ui.c.text_left("Before Freefall starts", x + 38.0, y + 14.0, theme::TITLE, t.ink);
    y += 28.0 + 14.0;
    let text = state::first_run_text(&m.recipients(), m.settings.voice_local, m.settings.memory_enabled);
    y += ui.c.text(&text, x, y, theme::BODY, t.ink, Some(w)).1 + 10.0;
    if m.settings.capture_app {
        let cy = y + 11.0;
        let lw = ui.c.text_left("App to share", x, cy, theme::CALLOUT, t.ink2);
        let cur = if m.settings.private_app.is_empty() { "Pick an app".to_string() } else { m.settings.private_app.clone() };
        if ui.popup_button(id("discapp"), R::new(x + lw + 8.0, cy - 11.0, 200.0, 22.0), &cur) {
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
            acts.push(Act::Changed);
        }
        y += 22.0 + 6.0;
        y += ui.c.text(&m.sending_text(), x, y, theme::CALLOUT, t.ink2, Some(w)).1 + 12.0;
    } else {
        y += ui.c.text(state::PRIVATE_MODE_HINT, x, y, theme::CALLOUT, t.ink2, Some(w)).1 + 12.0;
    }
    let enabled = !(m.settings.capture_app && m.settings.private_app.is_empty());
    let (c, bw) = comps::primary_button(ui, x, y, "I understand");
    if !enabled {
        ui.c.rrect(R::new(x, y, bw, 28.0), 7.0, t.surface.a(0.5));
    }
    if c && enabled {
        acts.push(Act::Accept);
    }
    let alt = if m.settings.capture_app { "Share the whole screen" } else { "Use Private mode instead" };
    if comps::link_button(ui, x + bw + 10.0, y + 7.0, alt) {
        m.settings.capture_app = !m.settings.capture_app;
        acts.push(Act::Changed);
    }
    let _ = gfx::measure;
    comps::window_rim(ui, win, comps::WINDOW_RADIUS);
    match comps::traffic_lights(ui, 20.0, TITLEBAR / 2.0, active, false) {
        Some(Light::Close) => acts.push(Act::Close),
        Some(Light::Minimize) => acts.push(Act::Minimize),
        None => {}
    }
    acts
}

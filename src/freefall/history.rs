//! History (app/Sources/FreefallApp/HistoryView.swift): 780×520, a searchable
//! 230 pt sidebar of tasks grouped by day and a detail with per-step clocks.

use super::comps::{self, Light};
use super::gfx::{self, R, Rgba};
use super::model::Model;
use super::settings::sidebar_frame;
use super::state::{self, Step, StepStatus, TaskRecord};
use super::theme::{self, icon};
use super::ui::{Ui, id};

pub const W: f32 = 780.0;
pub const H: f32 = 520.0;
const SIDEBAR: f32 = 230.0;

#[derive(Default)]
pub struct View {
    pub selection: Option<String>,
    pub query: String,
}

pub enum Act {
    Close,
    Minimize,
    Replay(String),
    CopyLog(String),
}

fn filtered<'a>(tasks: &'a [TaskRecord], q: &str) -> Vec<&'a TaskRecord> {
    let term = q.trim().to_lowercase();
    tasks.iter().filter(|t| term.is_empty() || t.title.to_lowercase().contains(&term)).collect()
}

fn detail_task<'a>(tasks: &'a [TaskRecord], q: &str, sel: Option<&str>) -> Option<&'a TaskRecord> {
    let v = filtered(tasks, q);
    v.iter().find(|t| Some(t.id.as_str()) == sel).or_else(|| v.iter().find(|t| t.state != "active")).or_else(|| v.first()).copied()
}

pub fn draw(ui: &mut Ui, v: &mut View, m: &Model, active: bool) -> Vec<Act> {
    let t = ui.t;
    let mut acts = vec![];
    let sb = sidebar_frame(ui, W, H, SIDEBAR);
    // Detail background: surface.
    let detail = R::new(SIDEBAR, 0.0, W - SIDEBAR, H);
    ui.c.set_clip(Some(R::new(SIDEBAR, 0.0, W - SIDEBAR, H)));
    ui.c.rrect(R::new(SIDEBAR - 20.0, 0.0, W - SIDEBAR + 20.0, H), comps::WINDOW_RADIUS, t.surface);
    ui.c.set_clip(None);

    // Search field in the sidebar.
    let sf = R::new(sb.x + 10.0, 40.0, sb.w - 20.0, 26.0);
    let fid = id("histsearch");
    ui.c.rrect(sf, 7.0, t.ink.a(0.06));
    if ui.st.focus == Some(fid) {
        ui.c.rrect_stroke(sf.inset(-2.0, -2.0), 9.0, t.canopy.a(0.5), 3.0);
    }
    ui.c.icon(icon::SEARCH, sf.x + 13.0, sf.cy(), 11.0, t.ink3);
    ui.text_input(fid, R::new(sf.x + 24.0, sf.y, sf.w - 28.0, sf.h), &mut v.query, "Search tasks", theme::BODY, t.ink, false);

    // Task list.
    let list = R::new(sb.x, sf.bottom() + 8.0, sb.w, sb.bottom() - sf.bottom() - 12.0);
    let lk = id("histlist");
    ui.begin_scroll(lk, list);
    let mut y = list.y + 2.0;
    let tasks = filtered(&m.tasks, &v.query);
    let today = state::local_day(state::now());
    let groups: [(&str, Vec<&TaskRecord>); 3] = [
        ("Today", tasks.iter().filter(|x| state::local_day(x.started) == today).copied().collect()),
        ("Yesterday", tasks.iter().filter(|x| state::local_day(x.started) == today - 1).copied().collect()),
        ("Earlier", tasks.iter().filter(|x| state::local_day(x.started) < today - 1).copied().collect()),
    ];
    let shown = detail_task(&m.tasks, &v.query, v.selection.as_deref()).map(|x| x.id.clone());
    for (name, items) in groups.iter() {
        if items.is_empty() {
            continue;
        }
        ui.c.text(name, sb.x + 18.0, y + 6.0, theme::CAPTION, t.ink3, None);
        y += 24.0;
        for task in items {
            let r = R::new(sb.x + 8.0, y, sb.w - 16.0, 40.0);
            let resp = ui.area(id(&task.id), r);
            if shown.as_deref() == Some(task.id.as_str()) {
                ui.c.rrect(r, 8.0, t.sidebar_sel);
            } else if resp.hover {
                ui.c.rrect(r, 8.0, t.sidebar_sel.a(0.4));
            }
            let st = if task.state == "active" { StepStatus::Active } else if task.landed() { StepStatus::Done } else { StepStatus::Failed };
            comps::step_glyph(ui, r.x + 8.0, r.cy(), st, ui.time);
            let dur = state::format_duration(task.duration());
            let (dw, _) = gfx::measure(&dur, theme::MONO, None);
            ui.c.text_left(&dur, r.right() - 8.0 - dw, r.cy(), theme::MONO, t.ink3);
            let tx = r.x + 8.0 + 16.0 + 8.0;
            let tw = r.right() - 8.0 - dw - 8.0 - tx;
            ui.c.text(&gfx::ellipsize(&task.title, theme::BODY, tw), tx, r.y + 4.0, theme::BODY, t.ink, None);
            ui.c.text(&state::clock_time(task.started), tx, r.y + 21.0, theme::CAPTION, t.ink3, None);
            if resp.clicked {
                v.selection = Some(task.id.clone());
            }
            y += 42.0;
        }
    }
    ui.end_scroll(lk, list, y + 8.0);

    // Detail.
    match detail_task(&m.tasks, &v.query, v.selection.as_deref()).cloned() {
        None => {
            let msg = if v.query.trim().is_empty() { "No tasks yet" } else { "No tasks match your search" };
            ui.c.text_center(msg, detail, theme::BODY, t.ink2);
        }
        Some(task) => draw_detail(ui, detail, &task, &mut acts),
    }

    comps::window_rim(ui, R::new(0.0, 0.0, W, H), comps::WINDOW_RADIUS);
    match comps::traffic_lights(ui, 22.0, 22.0, active, false) {
        Some(Light::Close) => acts.push(Act::Close),
        Some(Light::Minimize) => acts.push(Act::Minimize),
        None => {}
    }
    if ui.input.keys.contains(&0x1B) && ui.st.focus.is_none() {
        acts.push(Act::Close);
    }
    acts
}

const CLOCK_NAMES: [&str; 6] = ["See", "Send", "Think", "Act", "App", "Check"];

fn clock_colors(t: &theme::Theme) -> [Rgba; 6] {
    [t.ink3, t.ink3.a(0.5), t.canopy, t.canopy_hi.a(0.6), t.sky, t.sky.a(0.45)]
}

fn hatch(ui: &mut Ui, r: R) {
    let t = ui.t;
    ui.c.rrect(r, 2.0, t.hold.a(0.25));
    let old = ui.c.clip_rect();
    let abs = r.offset(ui.c.off.0, ui.c.off.1);
    ui.c.set_clip_abs(Some(match old {
        Some(o) => abs.intersect(&o),
        None => abs,
    }));
    let mut x = r.x - r.h;
    while x < r.right() {
        ui.c.line(x, r.bottom(), x + r.h, r.y, t.hold, 1.6);
        x += 4.0;
    }
    ui.c.set_clip_abs(old);
}

fn meta_line(task: &TaskRecord, waited: f64) -> String {
    let today = state::local_day(state::now());
    let d = state::local_day(task.started);
    let day = if d == today {
        "Today".to_string()
    } else if d == today - 1 {
        "Yesterday".to_string()
    } else {
        state::short_date(task.started)
    };
    let mode = {
        let mut c = task.mode.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let mut s = format!("{day} {} · {mode} · {} actions · {:.1} s", state::clock_time(task.started), task.steps.len(), task.duration());
    if waited > 0.0 {
        s += &format!(", {:.1} s of it waiting for you", waited / 1000.0);
    }
    s
}

fn draw_detail(ui: &mut Ui, area: R, task: &TaskRecord, acts: &mut Vec<Act>) {
    let t = ui.t;
    let dk = id("histdetail");
    ui.begin_scroll(dk, area);
    let x = area.x + 20.0;
    let w = area.w - 40.0;
    let mut y = area.y + 20.0 + 24.0;
    let scale = task.steps.iter().map(Step::total_ms).fold(1.0f64, f64::max);
    let waited: f64 = task.steps.iter().filter_map(|s| s.waited_ms).sum();
    let (_, th) = ui.c.text(&task.title, x, y, theme::TITLE, t.ink, Some(w));
    y += th + 4.0;
    let (_, mh) = ui.c.text(&meta_line(task, waited), x, y, theme::CAPTION, t.ink2, Some(w));
    y += mh + 14.0;
    if !task.notes.is_empty() {
        let n = task.notes.join(" ");
        let nh = gfx::measure(&n, theme::BODY, Some(w - 24.0)).1;
        let r = R::new(x, y, w, nh + 24.0);
        ui.c.rrect(r, theme::R_CARD, t.surface_sunken);
        ui.c.text(&n, x + 12.0, y + 12.0, theme::BODY, t.ink2, Some(w - 24.0));
        y += r.h + 14.0;
    }
    // Legend
    let colors = clock_colors(&t);
    let mut lx = x;
    let ly = y + 7.0;
    for i in 0..6 {
        ui.c.rrect(R::new(lx, ly - 4.0, 8.0, 8.0), 2.0, colors[i]);
        lx += 12.0 + ui.c.text_left(CLOCK_NAMES[i], lx + 12.0, ly, theme::CAPTION, t.ink2) + 12.0;
    }
    hatch(ui, R::new(lx, ly - 4.0, 8.0, 8.0));
    ui.c.text_left("Waited for you", lx + 12.0, ly, theme::CAPTION, t.ink2);
    y += 14.0 + 14.0;
    // Action rows
    for (i, s) in task.steps.iter().enumerate() {
        if i > 0 {
            ui.c.rrect(R::new(x, y, w, 0.5), 0.0, t.hairline);
        }
        let has_wait = s.waited_ms.is_some_and(|v| v > 0.0);
        let rh = 9.0 + 30.0 + 9.0;
        let cy = y + rh / 2.0;
        ui.c.text_left(&(i + 1).to_string(), x, cy, theme::MONO, t.ink3);
        let tx = x + 16.0 + 10.0;
        ui.c.text(&gfx::ellipsize(&s.line, theme::MONO, 170.0), tx, cy - 15.0, theme::MONO, t.ink, None);
        ui.c.text(&gfx::ellipsize(&s.text, theme::CAPTION, 170.0), tx, cy + 1.0, theme::CAPTION, t.ink3, None);
        let gx = tx + 170.0 + 10.0;
        let ok = s.ok.unwrap_or(s.status == StepStatus::Done);
        if ok {
            comps::check(ui, gx + 4.0, cy, 8.0, t.canopy, 1.6);
        } else {
            ui.c.line(gx + 1.0, cy - 3.0, gx + 7.0, cy + 3.0, t.cutaway, 1.6);
            ui.c.line(gx + 7.0, cy - 3.0, gx + 1.0, cy + 3.0, t.cutaway, 1.6);
        }
        let bx0 = gx + 8.0 + 10.0;
        let bw = 230.0;
        let values = [s.see, s.send, s.think, s.act, s.app, s.check].map(|v| v.unwrap_or(0.0));
        let by = if has_wait { cy - 9.0 } else { cy - 5.0 };
        let mut bx = bx0;
        for k in 0..6 {
            let wv = (values[k] / scale * bw as f64).max(0.0) as f32;
            if wv <= 0.0 {
                continue;
            }
            if k == 3 && has_wait {
                let ww = wv.min((s.waited_ms.unwrap_or(0.0) / scale * bw as f64) as f32);
                ui.c.rrect(R::new(bx, by, (wv - ww).max(1.0), 10.0), 2.0, colors[3]);
                hatch(ui, R::new(bx + (wv - ww).max(1.0), by, ww, 10.0));
                bx += wv.max(1.0) + 1.0;
            } else {
                ui.c.rrect(R::new(bx, by, wv.max(1.5), 10.0), 2.0, colors[k]);
                bx += wv.max(1.5) + 1.0;
            }
        }
        if let Some(wt) = s.waited_ms.filter(|v| *v > 0.0) {
            ui.c.text(&format!("waited {:.1} s for you", wt / 1000.0), bx0, by + 12.0, gfx::Font::sans(9.5, 400), t.hold, None);
        }
        let tot = format!("{:.2} s", s.total_ms() / 1000.0);
        let (tw, _) = gfx::measure(&tot, theme::MONO_STRONG, None);
        ui.c.text_left(&tot, x + w - tw, cy, theme::MONO_STRONG, t.ink);
        y += rh;
    }
    y += 14.0;
    let (c1, w1) = comps::secondary_button(ui, x, y, "Replay in Dry-run");
    if c1 {
        acts.push(Act::Replay(task.title.clone()));
    }
    let (c2, _) = comps::secondary_button(ui, x + w1 + 8.0, y, "Copy log");
    if c2 {
        let log = task.steps.iter().map(|s| format!("{}\t{:.2} s", s.line, s.total_ms() / 1000.0)).collect::<Vec<_>>().join("\n");
        acts.push(Act::CopyLog(log));
    }
    y += 28.0 + 20.0;
    ui.end_scroll(dk, area, y);
}

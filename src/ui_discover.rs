//! The "Entdecken" page: app suggestions by category (`crate::catalog`), each with one button.

use super::*;
use crate::i18n::tr;
use crate::catalog::{CATEGORIES, Entry, Source};

#[derive(Default)]
pub(super) struct DiscoverUi {
    pub category: usize,
    pub query: String,
}

/// What the button of an entry says and the label of its kind.
fn kind(e: &Entry) -> (&'static str, Color, &'static str, Icon) {
    match e.source {
        Source::Mac(..) => (tr("Mac-App"), GREEN, tr("Laden"), Icon::Download),
        Source::Winget(_) => (tr("Windows-Fassung"), Color::BLUE, tr("Installieren"), Icon::Download),
        Source::Store(_) => ("Microsoft Store", Color::BLUE, tr("Installieren"), Icon::Download),
        Source::Web(_) => (tr("Webseite"), ORANGE, tr("Öffnen"), Icon::Link),
    }
}

impl MachdockApp {
    pub(super) fn page_discover(&mut self, ui: &mut Ui) {
        ui.heading(tr("Entdecken"));
        ui.secondary(tr("Bekannte und nützliche Apps zum direkten Installieren. „Mac-App“ lädt die Mac-Fassung und öffnet sie in Machdock; sie läuft dann in der Machdock-Runtime. Bei Programmen, deren Mac-Fassung unter Windows nicht läuft, installiert Machdock die Windows-Fassung desselben Programms."));
        ui.space(6.0);
        ui.add(TextEdit::new(&mut self.disc.query).hint(tr("Alle Kategorien durchsuchen")).width(320.0));
        ui.space(4.0);

        let query = self.disc.query.trim().to_lowercase();
        let mut list: Vec<&'static Entry> = Vec::new();
        if query.is_empty() {
            let before = self.disc.category;
            let mut picked = before;
            ui.grid(3, 8.0, |ui, col| {
                let w = ui.available_width();
                for (i, c) in CATEGORIES.iter().enumerate().filter(|(i, _)| i % 3 == col) {
                    if ui.add(Button::new(tr(c.name)).small().width(w).selected(i == before)).clicked() {
                        picked = i;
                    }
                }
            });
            if picked != before {
                self.disc.category = picked;
                ui.ctx.request_relayout();
            }
            let c = &CATEGORIES[self.disc.category.min(CATEGORIES.len() - 1)];
            ui.space(10.0);
            ui.subheading(tr(c.name));
            list.extend(c.apps);
        } else {
            for e in CATEGORIES.iter().flat_map(|c| c.apps) {
                let hit = e.name.to_lowercase().contains(&query) || e.about.to_lowercase().contains(&query) || tr(e.about).to_lowercase().contains(&query);
                if hit && !list.iter().any(|x| x.name == e.name) {
                    list.push(e);
                }
            }
            ui.space(10.0);
            ui.subheading(&crate::tf!("{} Treffer", list.len()));
        }
        if list.is_empty() {
            ui.secondary(tr("Nichts gefunden."));
            return;
        }

        let idle = self.busy.is_none();
        let mut chosen: Option<&'static Entry> = None;
        ui.grid(2, 12.0, |ui, col| {
            for e in list.iter().enumerate().filter(|(i, _)| i % 2 == col).map(|(_, e)| *e) {
                let (label, color, action, icon) = kind(e);
                ui.card(|ui| {
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 150.0).max(120.0);
                        ui.vertical(w, |ui| {
                            ui.strong(e.name);
                            ui.caption(tr(e.about));
                            badge(ui, label, color);
                        });
                        ui.horizontal_right(|ui| {
                            ui.add_enabled(idle, |ui| {
                                let b = Button::new(action).icon(icon);
                                let b = if matches!(e.source, Source::Mac(..)) { b.prominent() } else { b };
                                if ui.add(b).clicked() {
                                    chosen = Some(e);
                                }
                            });
                        });
                    });
                });
            }
        });
        if let Some(e) = chosen {
            self.discover_get(ui.ctx, e);
        }
    }

    fn discover_get(&mut self, ctx: &mut Context, e: &'static Entry) {
        match e.source {
            Source::Mac(url, size, sha) => {
                let Some(file) = crate::catalog::mac_file_name(url) else { return };
                // one folder per release, so that two apps with a file of the same name do not collide
                let dir = install::cache_dir().join("entdecken").join(&sha[..12]);
                self.spawn(&crate::tf!("Lade {} …", e.name), move |progress| {
                    Msg::Fetched(oss::fetch(url, file, size, Some(sha), &dir, progress).map_err(|e| format!("{e:#}")))
                });
            }
            Source::Winget(id) | Source::Store(id) => match winget::install_from(id, matches!(e.source, Source::Store(_))) {
                Ok(()) => ctx.toast(Some(Icon::Download), crate::tf!("{}: Die Installation läuft im Fenster von winget.", e.name)),
                Err(err) => self.show_error(format!("{err:#}")),
            },
            Source::Web(url) => airdrop_page::open_link(url),
        }
    }
}

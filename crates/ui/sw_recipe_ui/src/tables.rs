//! The tables of the project in a menu: the one a recipe runs on, and those a step takes besides.

use crate::read;
use egui::{Button, ScrollArea, TextEdit, Ui};
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{Tip, Tone, UiExt as _};
use ww_si::Millis;

/// The width of the menu, in points.
const WIDTH: f32 = 280.0;
/// The most of its height the menu gives to the tables, in points.
const HEIGHT: f32 = 320.0;
/// How soon a read that failed is made again.
const RETRY: Millis<u32> = Millis::new(3_000);

/// The button `label` with a menu of tables that `list` draws, `off` with a reason; `help` says what the one chosen is for.
/// The one chosen.
pub fn add_table(
    ui: &mut Ui,
    label: &str,
    help: &str,
    off: Option<String>,
    list: impl FnOnce(&mut Ui) -> Option<DataPathOwned>,
) -> Option<DataPathOwned> {
    let mut chosen = None;
    let button = ui.add_enabled_ui(off.is_none(), |ui| {
        ui.menu_button(format!("{} {label} {}", ph::PLUS, ph::CARET_DOWN), |ui| {
            chosen = list(ui);
            if chosen.is_some() {
                ui.close();
            }
        })
        .response
    });
    Tip::new("Add a table").text(help).off_because(off).show(button.inner);
    chosen
}

/// The tables of the project, and what is typed to find one.
#[derive(Default)]
pub(crate) struct TableList {
    all: Vec<DataPathOwned>,
    has_more: bool,
    find: String,
}

impl TableList {
    /// Takes the tables there are now.
    fn take(&mut self, all: Vec<DataPathOwned>, has_more: bool) {
        (self.all, self.has_more) = (all, has_more);
    }

    /// The tables whose path holds what is typed, `now` among them marked; `off` says why one can't be chosen, and `help` what
    /// a click does. The one that was clicked.
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        help: &str,
        now: Option<&DataPathOwned>,
        off: impl Fn(&DataPathOwned) -> Option<&'static str>,
    ) -> Option<DataPathOwned> {
        ui.set_min_width(WIDTH);
        let label = ui.label("Find a table");
        let field = ui.add(TextEdit::singleline(&mut self.find).desired_width(WIDTH)).labelled_by(label.id);
        Tip::new("Find a table").text("Lists the tables with this in their path.").show(field);
        let find = self.find.trim().to_lowercase();
        let found: Vec<&DataPathOwned> = self.all.iter().filter(|path| path.0.to_lowercase().contains(&find)).collect();
        if found.is_empty() {
            ui.muted_label("No table of the project is called so.");
        }
        let row = ui.spacing().interact_size.y;
        let mut chosen = None;
        ScrollArea::vertical().max_height(HEIGHT).show_rows(ui, row, found.len(), |ui, rows| {
            for path in found.get(rows).unwrap_or_default() {
                let (title, off) = (sw_panels::shown(&path.0), off(path));
                let button = ui.add_enabled(off.is_none(), Button::selectable(now == Some(*path), title.as_str()));
                if Tip::new(title).text(help).off_because(off).show(button).clicked() {
                    chosen = Some((*path).clone());
                }
            }
        });
        if self.has_more {
            ui.muted_label("The project has more tables than are listed here.");
        }
        chosen
    }
}

/// The tables of the project of an [Api] in a menu, read again with each change of the project's data.
pub struct TableMenu {
    api: Api,
    feed: Feed<(Vec<DataPathOwned>, bool), Failed, Changes>,
    list: TableList,
    failed: Option<String>,
}

impl TableMenu {
    /// The tables of the project of `api`.
    pub fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data)),
            api,
            list: TableList::default(),
            failed: None,
        }
    }

    /// Takes what was read since the last frame; never waits. Call it once a frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        let read = || sw_panels::run(api, Spec::read("data.list"), |caller| async move { read::tables(&caller).await });
        let came = self.feed.poll(ctx, read).into_iter().filter_map(Result::ok).next_back();
        if let Some((all, has_more)) = came {
            self.failed = None;
            self.list.take(all, has_more);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.failed = Some(why);
        }
    }

    /// The tables with a field to find one; `help` says what a click does, and `off` why a table can't be chosen. The one that
    /// was clicked.
    pub fn ui(&mut self, ui: &mut Ui, help: &str, off: impl Fn(&DataPathOwned) -> Option<&'static str>) -> Option<DataPathOwned> {
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        self.list.ui(ui, help, None, off)
    }
}

/// The table a recipe runs on, chosen among those of the project.
#[derive(Default)]
pub(crate) struct Tables {
    pub(crate) list: TableList,
    pub(crate) chosen: Option<DataPathOwned>,
}

impl Tables {
    /// Takes the tables there are now.
    pub(crate) fn take(&mut self, all: Vec<DataPathOwned>, has_more: bool) {
        self.list.take(all, has_more);
    }

    /// Why the recipe cannot run on the table chosen.
    pub(crate) fn off(&self) -> Option<&'static str> {
        let list = &self.list;
        match &self.chosen {
            None => Some("no table is chosen to run on"),
            Some(chosen) if !list.has_more && !list.all.contains(chosen) => Some("the table to run on is not in the project any more"),
            Some(_) => None,
        }
    }

    /// The menu. Whether another table was chosen.
    pub(crate) fn ui(&mut self, ui: &mut Ui) -> bool {
        let now = self.chosen.as_ref().map_or_else(|| "choose a table".to_owned(), |path| sw_panels::shown(&path.0));
        let mut is_changed = false;
        let button = ui.menu_button(format!("Runs on: {now} {}", ph::CARET_DOWN), |ui| {
            let picked = self.list.ui(ui, "Runs the steps on this table.", self.chosen.as_ref(), |_| None);
            if let Some(path) = picked {
                is_changed = self.chosen.as_ref() != Some(&path);
                self.chosen = Some(path);
                ui.close();
            }
        });
        Tip::new("The table")
            .text("The first step that is on takes this table. The table itself never changes.")
            .show(button.response);
        is_changed
    }
}

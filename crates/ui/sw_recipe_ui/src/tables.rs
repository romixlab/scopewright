//! The table a recipe runs on, chosen among those of the project.

use egui::{Button, ScrollArea, TextEdit, Ui};
use sw_api::sw_api_types::DataPathOwned;
use ve_theme::icons::ph;
use ve_theme::{Tip, UiExt as _};

/// The width of the menu, in points.
const WIDTH: f32 = 280.0;
/// The most of its height the menu gives to the tables, in points.
const HEIGHT: f32 = 320.0;

/// The tables of the project and the one chosen.
#[derive(Default)]
pub(crate) struct Tables {
    all: Vec<DataPathOwned>,
    has_more: bool,
    /// What is typed to find one.
    find: String,
    pub(crate) chosen: Option<DataPathOwned>,
}

impl Tables {
    /// Takes the tables there are now.
    pub(crate) fn take(&mut self, all: Vec<DataPathOwned>, has_more: bool) {
        (self.all, self.has_more) = (all, has_more);
    }

    /// Why the recipe cannot run on the table chosen.
    pub(crate) fn off(&self) -> Option<&'static str> {
        match &self.chosen {
            None => Some("no table is chosen to run on"),
            Some(chosen) if !self.has_more && !self.all.contains(chosen) => Some("the table to run on is not in the project any more"),
            Some(_) => None,
        }
    }

    /// The menu. Whether another table was chosen.
    pub(crate) fn ui(&mut self, ui: &mut Ui) -> bool {
        let now = self.chosen.as_ref().map_or_else(|| "choose a table".to_owned(), |path| sw_panels::shown(&path.0));
        let mut is_changed = false;
        let button = ui.menu_button(format!("Runs on: {now} {}", ph::CARET_DOWN), |ui| {
            ui.set_min_width(WIDTH);
            if let Some(path) = self.list(ui) {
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

    /// The tables whose path holds what is typed; the one that was clicked.
    fn list(&mut self, ui: &mut Ui) -> Option<DataPathOwned> {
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
                let title = sw_panels::shown(&path.0);
                let button = ui.add(Button::selectable(self.chosen.as_ref() == Some(*path), title.as_str()));
                if Tip::new(title).text("Runs the steps on this table.").show(button).clicked() {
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

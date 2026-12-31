//! The steps of every module in use as a menu of a table (DATA-17).

use crate::module_menu::{ModuleMenu, OnTable};
use egui::Ui;
use std::sync::Arc;
use sw_api::sw_data_api::StepRefOwned;
use sw_modules::StepModule;
use sw_recipe_ui::{StepName, steps_ui};
use ve_theme::ActionButton;

/// What was chosen in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepsWish {
    /// The view of this step on the table.
    Step(StepName),
    /// The panel of the recipe that made the table, or of a new one on it.
    Recipe,
    /// The export window with this format, as `session.exports` names it.
    Export(String),
    /// A call of the module of this entry, about the table.
    Call(StepRefOwned),
}

/// The menu of the steps that run on a table: the app's own and those of the programs a person allowed, each under the name
/// of its module. A choice only opens a view, and starts nothing by itself.
#[derive(Clone)]
pub struct StepsMenu {
    modules: Arc<dyn Fn() -> Vec<StepModule> + Send + Sync>,
    /// The entries that modules have for a table.
    entries: Option<ModuleMenu>,
    chosen: Option<StepsWish>,
}

impl StepsMenu {
    /// The steps that `modules` tells are in use, asked again while the menu is open.
    pub fn new(modules: impl Fn() -> Vec<StepModule> + Send + Sync + 'static) -> Self {
        Self { modules: Arc::new(modules), entries: None, chosen: None }
    }

    /// The same menu with the entries that modules have for a table under it (DATA-25).
    #[must_use]
    pub fn with_entries(self, entries: ModuleMenu) -> Self {
        Self { entries: Some(entries), ..self }
    }

    /// What was chosen since the last call.
    pub(crate) const fn take(&mut self) -> Option<StepsWish> {
        self.chosen.take()
    }

    /// What the menu holds for a table with the columns `columns`.
    pub(crate) fn ui(&mut self, ui: &mut Ui, columns: &eventfull_dataset::Columns) {
        let several = ActionButton::new("Several steps, as a recipe", "Opens the steps that made this table, or an empty list to add to.");
        if ui.add(several).clicked() {
            self.chosen = Some(StepsWish::Recipe);
        }
        ui.separator();
        if let Some(step) = steps_ui(ui, &(self.modules)()) {
            self.chosen = Some(StepsWish::Step(step));
        }
        if let Some(entries) = &self.entries {
            let columns: Vec<_> = columns.iter().map(|column| (column.name.as_str(), column.unit.symbol())).collect();
            if let Some(chosen) = entries.ui(ui, &OnTable::of(&columns)) {
                self.chosen = Some(chosen);
            }
        }
        if self.chosen.is_some() {
            ui.close();
        }
    }
}

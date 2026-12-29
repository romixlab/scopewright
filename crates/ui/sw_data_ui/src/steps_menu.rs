//! The steps of every module in use as a menu of a table (DATA-17).

use egui::Ui;
use std::sync::Arc;
use sw_modules::StepModule;
use sw_recipe_ui::{StepName, steps_ui};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip};

/// What was chosen in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepsWish {
    /// The view of this step on the table.
    Step(StepName),
    /// The panel of the recipe that made the table, or of a new one on it.
    Recipe,
}

/// The menu of the steps that run on a table: the app's own and those of the programs a person allowed, each under the name
/// of its module. A choice only opens a view, and starts nothing by itself.
#[derive(Clone)]
pub struct StepsMenu {
    modules: Arc<dyn Fn() -> Vec<StepModule> + Send + Sync>,
    chosen: Option<StepsWish>,
}

impl StepsMenu {
    /// The steps that `modules` tells are in use, asked again while the menu is open.
    pub fn new(modules: impl Fn() -> Vec<StepModule> + Send + Sync + 'static) -> Self {
        Self { modules: Arc::new(modules), chosen: None }
    }

    /// What was chosen since the last call.
    pub(crate) const fn take(&mut self) -> Option<StepsWish> {
        self.chosen.take()
    }

    /// The button and its menu.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let button = ui.menu_button(format!("Steps {}", ph::CARET_DOWN), |ui| {
            let several =
                ActionButton::new("Several steps, as a recipe", "Opens the steps that made this table, or an empty list to add to.");
            if ui.add(several).clicked() {
                self.chosen = Some(StepsWish::Recipe);
            }
            ui.separator();
            if let Some(step) = steps_ui(ui, &(self.modules)()) {
                self.chosen = Some(StepsWish::Step(step));
            }
            if self.chosen.is_some() {
                ui.close();
            }
        });
        Tip::new("Steps")
            .text("Opens the steps of every module in use, to run one on this table.")
            .show(button.response);
    }
}

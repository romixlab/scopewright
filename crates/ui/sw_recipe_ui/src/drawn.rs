//! What a step of a recipe has a person draw. The panel says which step and what goes into it; the crate that has the plot
//! of a table draws it.

use egui::Ui;
use eventfull_step_api::{DrawnAs, DrawnOwned, StepInfoOwned};
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_items::recipe::{RecipeInputOwned, RecipeStepOwned};
use sw_module_form::ModuleForm;
use sw_modules::StepModule;

/// The settings of `info` that a person draws, those whose shape this version knows. Another one is a row of the form.
pub fn drawn_of(info: &StepInfoOwned) -> impl Iterator<Item = &DrawnOwned> {
    info.drawn.iter().filter(|drawn| !matches!(drawn.shape, DrawnAs::Unknown(_)))
}

/// A step of a recipe with settings to draw, and what goes into it.
pub struct DrawnStep<'a> {
    /// Its number, the same wherever it is moved.
    pub key: u64,
    /// As the panel calls it: `2. Fit bands`.
    pub name: &'a str,
    /// What its module says of it.
    pub info: &'a StepInfoOwned,
    /// The tables and columns it names; empty for the table on hand with the columns that suit.
    pub inputs: &'a [RecipeInputOwned],
    /// The table that the recipe runs on.
    pub on: Option<&'a DataPathOwned>,
    /// The steps before it, those that are off too. Only for the step that is [open](DrawnSettings::opened).
    pub before: &'a [RecipeStepOwned],
    /// The modules in use.
    pub modules: &'a [StepModule],
}

/// Draws the settings of steps that a person draws, in the plot of what goes into the step. One step has its plot open at a
/// time.
pub trait DrawnSettings: Send {
    /// The number of the step whose plot is open.
    fn opened(&self) -> Option<u64>;

    /// Closes the plot: its step is gone, or another recipe is there.
    fn close(&mut self);

    /// A frame of the drawn settings of `step`, whose values are in `form`; never waits. Whether a value changed.
    fn ui(&mut self, ui: &mut Ui, step: &DrawnStep<'_>, form: &mut ModuleForm) -> bool;
}

//! Recipes in the window (DATA-20): the panel of one, and what it shares with the view of a single step.
//!
//! - [RecipePanel]: the steps in their order, each on or off, with its settings, its notes and what it found.
//! - [DrawnSettings]: what draws the bands, regions and places of a step, which the crate with the plot gives the panel.
//! - [SeriesPanel]: a recipe on many tables, and the summary with a row for each.
//! - [steps_ui] and [StepName]: the steps of every module in use as a menu.
//! - [RecipeWork]: a try or a run, asked and stopped; [Target]: the name its result gets.
//! - [TableMenu]: the tables of the project, to take one into a step.
//! - [TableFind] and [list_area]: a long list in a menu, for the menus of other crates too.
//! - [measured], [said], [field_title] and [listed]: numbers with their errors, words of a module, long lists.
//!
//! All goes through the area `data.recipes` of the command API, as the person at the window.

mod draft;
mod drawn;
mod find;
mod found;
mod inputs;
mod list;
mod menu;
mod panel;
mod read;
mod series;
mod step;
mod tables;
mod target;
mod words;
mod work;

pub use drawn::{DrawnSettings, DrawnStep, drawn_of};
pub use find::{ListIn, TableFind, list_area};
pub use list::listed;
pub use menu::{StepName, module_ui, steps_ui};
pub use panel::RecipePanel;
pub use series::SeriesPanel;
pub use tables::{TableMenu, add_table};
pub use target::{Target, TargetWords};
pub use words::{field_title, measured, said};
pub use work::{RecipeWork, Refusal, kept_at};

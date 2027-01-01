//! The entries that modules have for a table, in its menu on the Data page and in its tile (DATA-25).

use crate::steps_menu::StepsWish;
use crate::wish::DataWish;
use egui::Ui;
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_module_menus::{Entry, Row, Runs, rows_ui};
use sw_recipe_ui::StepName;
use ve_theme::props::hint;

/// What stands in the menu while some entries wait for the columns.
const NOT_READ: &str = "Some modules have entries for certain columns: they show once this table alone is picked and read";

/// The entries of modules that fit a table. A choice opens what the app's own menu opens, or has the window call the module.
#[derive(Clone)]
pub struct ModuleMenu {
    entries: Arc<dyn Fn() -> Vec<Entry> + Send + Sync>,
}

/// The table that was clicked.
pub(crate) struct OnTable<'t> {
    /// Its columns as far as they are read, each with its name and its unit.
    pub(crate) columns: &'t [(&'t str, &'t str)],
    /// Whether these are all it has.
    pub(crate) is_whole: bool,
    /// Why no step runs on it.
    pub(crate) step_off: Option<&'static str>,
    /// Why it is not exported.
    pub(crate) export_off: Option<&'static str>,
}

impl<'t> OnTable<'t> {
    /// An open table with these `columns`.
    pub(crate) const fn of(columns: &'t [(&'t str, &'t str)]) -> Self {
        Self { columns, is_whole: true, step_off: None, export_off: NO_EXPORT }
    }
}

/// Why this build exports no table.
#[cfg(target_arch = "wasm32")]
const NO_EXPORT: Option<&str> = Some("a web page writes no files: the desktop app exports it");
#[cfg(not(target_arch = "wasm32"))]
const NO_EXPORT: Option<&str> = None;

impl ModuleMenu {
    /// The entries that `entries` tells there are, asked again while the menu is open.
    pub fn new(entries: impl Fn() -> Vec<Entry> + Send + Sync + 'static) -> Self {
        Self { entries: Arc::new(entries) }
    }

    /// Draws the entries that fit the table `on` under a line; nothing where none does. What was chosen, once.
    pub(crate) fn ui(&self, ui: &mut Ui, on: &OnTable<'_>) -> Option<StepsWish> {
        let all = (self.entries)();
        let rows: Vec<Row<'_>> = all.iter().filter_map(|entry| row(entry, on)).collect();
        let waits = !on.is_whole && all.iter().any(|entry| entry.asks_for_columns() && entry.on_table(Some(on.columns)).is_none());
        if rows.is_empty() && !waits {
            return None;
        }
        ui.separator();
        let chosen = rows_ui(ui, &rows).and_then(Entry::runs);
        if waits {
            hint(ui, NOT_READ);
        }
        match chosen? {
            Runs::Step(step) => Some(StepsWish::Step(StepName {
                module: step.module.as_str().to_owned(),
                step: step.id.as_str().to_owned(),
            })),
            Runs::Export(format) => Some(StepsWish::Export(format)),
            Runs::Call(entry) => Some(StepsWish::Call(entry)),
            // they are off in the menu of a table
            Runs::Reader(_) | Runs::Pipeline(_) => None,
        }
    }
}

/// `entry` in the menu of the table `on`, where it fits.
fn row<'e>(entry: &'e Entry, on: &OnTable<'_>) -> Option<Row<'e>> {
    let place = entry.on_table(Some(on.columns))?;
    let off = match entry.runs() {
        Some(Runs::Step(_)) => on.step_off,
        Some(Runs::Export(_)) => on.export_off,
        _ => None,
    };
    Some(Row { entry, place, off })
}

/// What `chosen` in the menu of the table at `path` asks of the app.
pub(crate) fn wish(path: DataPathOwned, chosen: StepsWish) -> DataWish {
    match chosen {
        StepsWish::Step(step) => DataWish::StepOf(path, step),
        StepsWish::Recipe => DataWish::Recipe(path),
        StepsWish::Export(format) => DataWish::ExportAs(path, format),
        StepsWish::Call(entry) => DataWish::CallModule(path, entry),
    }
}

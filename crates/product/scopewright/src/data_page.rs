//! What the Data page asks of the app: the tiles of other crates it opens beside its list (DATA-1).

use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_api::sw_script_api::ScriptId;
use sw_data_ui::{EntryWidget, StepName};
use sw_panel_files::file::name_of;
use sw_panel_files_ui::PanelFileWidget;
use sw_script_ui::ScriptWidget;
use sw_step_ui::{RecipeWidget, SeriesWidget, StepWidget};
use ve_app::prelude::Widget;
use ve_app::{At, Shell, Side};

/// The share of the page the first tile takes; the list keeps the rest.
const TILE_SHARE: f32 = 0.62;

/// Opens the tile of `script`, or one that offers a new script, beside the list on the page shown.
pub(crate) fn open_script(shell: &mut Shell, script: Option<ScriptId>) {
    open(shell, Box::new(script.map_or_else(ScriptWidget::default, ScriptWidget::of)));
}

/// Opens the tile of the entry at `path` of the project beside the list: a file of `panels/` as the panel it writes.
pub(crate) fn open_entry(shell: &mut Shell, path: &DataPathOwned) {
    let tile: Box<dyn Widget> = match name_of(&path.0) {
        Some(_) => Box::new(PanelFileWidget::of(path)),
        None => Box::new(EntryWidget::of(path)),
    };
    open(shell, tile);
}

/// Opens the tile that runs a step on the tables at `paths` of the project beside the list: `step` where one was chosen.
pub(crate) fn open_step(shell: &mut Shell, paths: &[DataPathOwned], step: Option<StepName>) {
    let tile = StepWidget::of(paths);
    open(
        shell,
        Box::new(match step {
            Some(step) => tile.with_step(step),
            None => tile,
        }),
    );
}

/// Opens the panel of the recipe at `path` of the project, or of the one for the table there, beside the list.
pub(crate) fn open_recipe(shell: &mut Shell, path: &DataPathOwned) {
    open(shell, Box::new(RecipeWidget::of(path)));
}

/// Opens the panel that runs a recipe on each of the tables at `paths` of the project, beside the list.
pub(crate) fn open_series(shell: &mut Shell, paths: &[DataPathOwned]) {
    open(shell, Box::new(SeriesWidget::of(paths)));
}

/// Opens the tile of the entry `at` of this PC or of a place attached, beside the list.
pub(crate) fn open_elsewhere(shell: &mut Shell, at: &DataRefOwned) {
    if let Some(tile) = EntryWidget::in_place(at) {
        open(shell, Box::new(tile));
    }
}

/// Whether `widget` is a tile the page opened, or one like it: any but the page itself.
fn is_beside(widget: &dyn Widget) -> bool {
    !sw_data_ui::is_data(widget) && !sw_agent_ui::is_agent(widget)
}

/// Opens `widget` as a tab of the tiles beside the list, or right of it where there are none.
fn open(shell: &mut Shell, widget: Box<dyn Widget>) {
    if let Err(widget) = shell.open_widget_at(widget, is_beside, At::Tab) {
        shell.open_widget_beside(widget, Side::Right, TILE_SHARE);
    }
}

//! What the Data page asks of the app: the tiles of other crates it opens beside its list (DATA-1).

use sw_data_ui::DataWish;
use sw_script_ui::ScriptWidget;
use ve_app::prelude::Widget;
use ve_app::{At, Shell, Side};

/// The share of the page the first tile takes; the list keeps the rest.
const TILE_SHARE: f32 = 0.62;

/// Does what `wish` asks in `shell`, on the page shown.
///
/// # Errors
///
/// What cannot be done in this version, in a sentence.
pub(crate) fn follow(shell: &mut Shell, wish: &DataWish) -> Result<(), &'static str> {
    match wish {
        DataWish::Script(script) => {
            open(shell, Box::new(script.map_or_else(ScriptWidget::default, ScriptWidget::of)));
            Ok(())
        }
        // TODO(DATA-1): open the import window and the view of a step.
        DataWish::Import => Err("Importing a file into the project's data is not built yet"),
        DataWish::Step(_) => Err("Running a step on an entry is not built yet"),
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

//! Handing a lane or a stretch of the timeline to a tile's agent by dropping it on the tile (AI-29).

use egui::{Rect, Ui};
use sw_agent::TileId;
use sw_commands::Commands;

/// Takes what the person dropped in `area` of the tile `tile`: its link and one line about it go to the program's input,
/// where the person goes on typing. Why it was not handed over, for the tile to say.
pub(crate) fn take_drop(ui: &Ui, area: Rect, (_commands, _tile): (&Commands, TileId)) -> Result<(), String> {
    let _over = ui.rect_contains_pointer(area);
    // TODO(AI-29): the lanes and stretches the timeline lets be dragged, through `Commands::hand_over`; the tile's edge lit
    // while one is over it.
    Ok(())
}

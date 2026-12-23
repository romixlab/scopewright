//! Handing a lane or a stretch of the timeline to a tile's agent by dropping it on the tile (AI-29).

use egui::{CursorIcon, Rect, Stroke, StrokeKind, Ui};
use sw_agent::TileId;
use sw_commands::Commands;
use sw_panels::carry;
use ve_theme::Tokens;

/// Takes what the person dropped in `area` of the tile `tile`: its link and one line about it go to the program's input,
/// where the person goes on typing. While it is over the tile, the tile's edge is lit where an agent would take it, and
/// the pointer says no where none would. Why it was not handed over, for the tile to say.
pub(crate) fn take_drop(ui: &Ui, area: Rect, (commands, tile): (&Commands, TileId)) -> Result<(), String> {
    if !carry::carried(ui.ctx()) || !ui.rect_contains_pointer(area) {
        return Ok(());
    }
    if commands.agents_here().iter().any(|(agent, _)| *agent == tile) {
        ui.ctx().set_cursor_icon(CursorIcon::Copy);
        light(ui, area);
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
    }
    if !ui.input(|input| input.pointer.primary_released()) {
        return Ok(());
    }
    // A tile that is no target takes the drop too: the reason answers what the person did.
    let Some(what) = carry::take(ui.ctx()) else { return Ok(()) };
    commands.hand_over(tile, what).map_err(|why| why.to_string())
}

/// Lights the edge of `area`.
fn light(ui: &Ui, area: Rect) {
    let t = Tokens::of_ui(ui);
    let stroke = Stroke::new(t.stroke.medium, t.colors.accent);
    ui.painter().rect_stroke(area, t.radius.m, stroke, StrokeKind::Inside);
}

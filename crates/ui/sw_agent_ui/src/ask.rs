//! Handing a lane or a stretch of the timeline to a tile's agent by dropping it on the tile (AI-29).

use egui::{CursorIcon, Rect, Stroke, StrokeKind, Ui};
use sw_agent::TileId;
use sw_commands::Commands;
use sw_panels::{carry, notice};
use ve_theme::Tokens;

/// Takes what the person dropped in `area` of the tile `tile`: its link and one line about it go to the program's input,
/// where the person goes on typing. While it is over the tile, the tile's edge is lit where an agent would take it, and
/// the pointer says no where none would. A notice says why it was not handed over, or that less was than was dragged.
/// Whether it was, so the terminal takes the keyboard.
pub(crate) fn take_drop(ui: &Ui, area: Rect, (commands, tile): (&Commands, TileId)) -> bool {
    let ctx = ui.ctx();
    let Some(carried) = carry::carried(ctx).filter(|_| ui.rect_contains_pointer(area)) else {
        return false;
    };
    if !carried.is_refused() && commands.agents_here().iter().any(|(agent, _)| *agent == tile) {
        carried.point(ctx, CursorIcon::Copy);
        light(ui, area);
    } else {
        carried.point(ctx, CursorIcon::NotAllowed);
    }
    if !ui.input(|input| input.pointer.primary_released()) {
        return false;
    }
    // A tile that is no target takes the drop too: the reason answers what the person did.
    let Some(load) = carry::take(ctx) else { return false };
    let handed = load.what.and_then(|what| commands.hand_over(tile, what).map_err(|why| why.to_string()));
    match (&handed, load.aside) {
        (Err(why), _) => notice::raise(ctx, "Not handed over", why.as_str()),
        (Ok(()), Some(aside)) => notice::raise(ctx, "One lane handed over", aside),
        (Ok(()), None) => {}
    }
    handed.is_ok()
}

/// Lights the edge of `area`.
fn light(ui: &Ui, area: Rect) {
    let t = Tokens::of_ui(ui);
    let stroke = Stroke::new(t.stroke.medium, t.colors.accent);
    ui.painter().rect_stroke(area, t.radius.m, stroke, StrokeKind::Inside);
}

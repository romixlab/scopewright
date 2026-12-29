//! What a tile on entries of the project does in a frame, those of a recipe and of a step alike.

use egui::Ui;
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use ve_theme::UiExt as _;
use ve_widget::Widget;

/// A tile on entries of the project, whose panel may keep a result there.
pub(crate) trait EntryTile: Widget + Sized {
    /// What it shows of its entry.
    type Panel;
    /// How to give it an entry, said while it has none.
    const EMPTY: &'static str;
    /// Draws the panel.
    const DRAW: fn(&mut Self::Panel, &mut Ui);
    /// Takes the path of the result that the panel kept since the last call.
    const TAKE_KEPT: fn(&mut Self::Panel) -> Option<DataPathOwned>;

    /// Whether it is on an entry.
    fn has_entry(&self) -> bool;

    /// Its panel; `None` while it could not be made.
    fn panel(&mut self) -> Option<&mut Self::Panel>;

    /// The session in front in its window.
    fn session(&self) -> Option<SessionId>;
}

/// Draws a frame of `tile`, and tells the Data page of the result its panel kept.
pub(crate) fn ui<T: EntryTile>(tile: &mut T, ui: &mut Ui) {
    if !tile.has_entry() {
        sw_panels::tile::tell(ui, tile, sw_panels::tile::Is::Panel);
        ui.muted_label(T::EMPTY);
        return;
    }
    sw_panels::tile::show(tile, ui, T::panel, T::DRAW);
    if let Some(path) = tile.panel().and_then(T::TAKE_KEPT)
        && let Some(session) = tile.session()
    {
        sw_data_ui::show_entry(ui.ctx(), session, path);
    }
}

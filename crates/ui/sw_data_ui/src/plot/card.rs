//! The card of the row under the pointer, as the timeline has one for a sample.

use super::pins::Pin;
use egui::{Id, Pos2, Rect, Ui};
use eventfull_timeline::card::value::ValueCard;
use eventfull_timeline::theme::{Theme, install_fonts};
use eventfull_view::card::{CARD_FIELDS_MAX, Mark, Row};

/// What of the plot the card is about.
pub(super) struct About {
    /// The place of the row's point on the screen.
    pub(super) at: Pos2,
    /// The curve the pointer is at.
    pub(super) curve: usize,
}

/// Shows the card of `pin`, a row of the table the legend calls `legend`, beside its column in `area`, within `room`.
///
/// It has what lies across and the curves from the one the pointer is at on, as many as a card holds; the line under the
/// plot says every one.
pub(super) fn show(ui: &Ui, id: Id, (room, area): (Rect, Rect), (legend, pin): (Option<String>, &Pin), about: &About) {
    // the card is in the timeline's own fonts, which egui has from the next frame on
    if !install_fonts(ui.ctx()) {
        return;
    }
    let theme = if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT };
    let title = legend.map_or_else(|| pin.name(), |legend| format!("{legend}, {}", pin.name()));
    let said = pin.said_from(about.curve);
    let fields: Vec<_> = said
        .iter()
        .take(CARD_FIELDS_MAX)
        .map(|(name, value, unit)| Row { heading: None, name, value, unit, mark: Mark::None })
        .collect();
    let card = ValueCard { title: &title, key: None, fields: &fields };
    card.show(ui, (id, &theme), (room, area), about.at);
}

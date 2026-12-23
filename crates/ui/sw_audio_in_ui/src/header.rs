//! The panel's header: the role and the person's label of its device, the phase, the endpoint and its device, how many notices it has, how it is opened.

use crate::look;
use crate::notices::Row;
use crate::place;
use crate::view::{Asked, View};
use egui::Ui;
use sw_audio_in::{Card, Phase};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// Draws the header of `view`, showing `card` (the card or, while absent, the one it waits for) in `phase` with the notices
/// `rows`; a label typed goes to `asked`.
pub(crate) fn header(ui: &mut Ui, view: &View, card: Option<&Card>, (phase, rows): (Phase, &[Row]), asked: &mut Option<Asked>) {
    ui.horizontal(|ui| {
        // the row is as high as the label's field from its first item on, so all of them stand on one line
        ui.set_min_height(Tokens::of_ui(ui).chrome.text_field);
        ui.badge(
            view.role.as_str(),
            Tone::Neutral,
            "The role the card is bound to: layouts, agents and recordings name it",
        );
        place::label(ui, view, card, asked);
        ui.badge(phase.word(), look::phase_tone(phase), look::phase_about(phase));
        if let Some(card) = card {
            let endpoint = &card.probe.endpoint;
            Tip::new("Input")
                .text("The input as the system names it, and the device it belongs to")
                .show(ui.label(format!("{} · {}", endpoint.name, endpoint.device)));
        }
        if !rows.is_empty() {
            let blocking = rows.iter().any(Row::blocks);
            let (tone, about) = if blocking {
                (Tone::Crit, "Notices, one of them keeping a recording from starting: see Notices below")
            } else {
                (Tone::Warn, "Notices: warnings about this input, see Notices below")
            };
            let count = rows.len();
            ui.badge(format!("{count} notice{}", if count == 1 { "" } else { "s" }), tone, about);
        }
        if let Some(card) = card {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                Tip::new("Backend")
                    .text("How the input is opened: exclusively, nothing else shares it or converts its samples")
                    .show(ui.muted_label(card.probe.backend.as_str()));
            });
        }
    });
}

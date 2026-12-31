//! What the page says of the module programs that Scopewright withdrew (DATA-23), and of the list that names them.

use sw_export_programs::{ProgramRow, Withdrawn, WithdrawnState};
use sw_panels::clock;
use ve_theme::{Tip, Tone, UiExt as _};

/// The badge of a withdrawn program.
const WITHDRAWN: &str = "Withdrawn";

/// Says of a withdrawn program why, since when, and what follows; nothing of any other.
pub(super) fn said(ui: &mut egui::Ui, row: &ProgramRow) {
    let Some(Withdrawn { what, is_allowed }) = &row.withdrawn else {
        return;
    };
    let tone = if *is_allowed { Tone::Warn } else { Tone::Crit };
    ui.horizontal_wrapped(|ui| {
        ui.badge(
            WITHDRAWN,
            tone,
            "Scopewright found a fault in these very files and signed that they are not to be used",
        );
        ui.label(format!("Scopewright withdrew version {} on {}: {}", what.version, what.since, what.reason));
    });
    ui.label(if *is_allowed {
        "You allowed it all the same, after you could read this. “Forget” takes that back."
    } else {
        "It does not start, and its signature allows nothing. A newer version is a program of its own. You may still allow this one by \
         hand, as a program that nobody signed; what you allowed before does not count."
    });
}

/// Says in the question about a withdrawn program what the person answers to.
pub(super) fn asked(ui: &mut egui::Ui, withdrawn: &Withdrawn) {
    let Withdrawn { what, .. } = withdrawn;
    ui.horizontal_wrapped(|ui| {
        ui.badge(WITHDRAWN, Tone::Crit, "Who makes Scopewright says not to use these very files");
        ui.label(format!(
            "Scopewright withdrew it on {}: {} Allow it only when you know that this does not matter to you.",
            what.since,
            sentence(&what.reason)
        ));
    });
}

/// `text` with an end.
fn sentence(text: &str) -> String {
    let is_ended = text.ends_with(['.', '!', '?']);
    if is_ended { text.to_owned() } else { format!("{text}.") }
}

/// Says which list of withdrawn programs is in use and when it was last refreshed, and why another one does not count.
pub(super) fn list(ui: &mut egui::Ui, state: &WithdrawnState) {
    if let Some(notice) = &state.notice {
        ui.horizontal_wrapped(|ui| {
            ui.badge("Notice", Tone::Warn, "A list of withdrawn programs does not count");
            ui.label(notice);
        });
    }
    let refreshed = state
        .refreshed
        .map_or_else(|| "not refreshed yet".to_owned(), |at| format!("last refreshed {}", clock::day_and_time(at)));
    let text = match state.number {
        Some(number) => format!("List of withdrawn programs: number {number}, {refreshed}."),
        None => "List of withdrawn programs: none yet.".to_owned(),
    };
    Tip::new("Withdrawn programs")
        .text(
            "Signed programs that Scopewright no longer lets start, each with the reason. The list is signed too. It comes with \
             Scopewright, and the check for updates refreshes it; with updates off, only a new version does",
        )
        .show(ui.muted_label(text));
}

//! The screen: whether bytes arrive, then what the port received as a terminal shows it.

use crate::receiving::{Flow, Receiving};
use egui::Ui;
use ve_terminal::{NoLinks, SharedTerminal, TerminalView};
use ve_theme::UiExt as _;
use ve_theme::{Tip, Tone};

/// The line over the screen: whether chunks arrive, how many bytes came and how many were lost.
fn status(ui: &mut Ui, receiving: &Receiving) {
    let (received, lost) = receiving.counts();
    ui.horizontal(|ui| {
        match receiving.flow() {
            Flow::Off => Tip::new("Not receiving")
                .text("The port is not reached: nothing is opened")
                .show(ui.muted_label("Not receiving")),
            Flow::Opening => Tip::new("Opening").text("Waiting for the port").show(ui.muted_label("Opening the receive stream…")),
            Flow::Live => Tip::new("Received")
                .text("Bytes received since it opened")
                .show(ui.muted_label(format!("Receiving: {received}"))),
            Flow::Down => ui.badge("link down", Tone::Warn, "The link to the device went down; receiving resumes by itself"),
            Flow::Stopped(why) => ve_theme::props::notice(ui, Tone::Crit, format!("Receiving stopped: {why}")),
        };
        if lost.get() > 0 {
            ui.badge(format!("{lost} lost"), Tone::Warn, "Bytes the device or the link dropped: the screen misses them");
        }
        let skipped = receiving.skipped().get();
        if skipped > 0 {
            let why = "Chunks the screen dropped because it fell behind the port: it misses them";
            ui.badge(format!("{skipped} chunks skipped"), Tone::Warn, why);
        }
    });
}

/// Draws whether `receiving` runs, then the screen of `terminal` in `view`.
pub(crate) fn show(ui: &mut Ui, (view, terminal): (&mut TerminalView, &SharedTerminal), receiving: &Receiving) {
    status(ui, receiving);
    view.show(ui, terminal, &NoLinks);
}

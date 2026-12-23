//! The screen: the terminal's rows, scrollback first, in monospace with the colours the device gave, kept at the
//! newest row while the person doesn't scroll up.

use crate::receiving::{Flow, Receiving};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, ScrollArea, TextStyle, Ui};
use std::sync::Arc;
use sw_uart::terminal::{Ink, Run, Terminal};
use ve_theme::UiExt as _;
use ve_theme::{Tip, Tokens, Tone};
use ww_si::Index;

/// The colour of `ink` in the theme of `tokens`: the ANSI colours as their nearest tokens, so they follow light and
/// dark; a colour the device gave exactly as it is.
fn color(ink: Ink, tokens: &Tokens, text: Color32) -> Color32 {
    let colors = &tokens.colors;
    match ink {
        Ink::Default => text,
        Ink::Rgb([r, g, b]) => Color32::from_rgb(r, g, b),
        Ink::Ansi(index) => match index % 8 {
            0 => colors.text_muted,
            1 => colors.crit,
            2 => colors.good,
            3 => colors.warn,
            4 => colors.figure.blue.ink,
            5 => colors.figure.purple.ink,
            6 => colors.figure.teal.ink,
            _ => colors.text,
        },
    }
}

/// The row `runs` as one laid-out line.
fn line(runs: &[Run], tokens: &Tokens, (font, text): (&FontId, Color32)) -> LayoutJob {
    let mut job = LayoutJob::default();
    for run in runs {
        let color = color(run.ink, tokens, if run.bold { tokens.colors.title } else { text });
        job.append(&run.text, 0.0, TextFormat::simple(font.clone(), color));
    }
    job
}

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

/// Draws whether `receiving` runs, then the rows of `terminal`.
pub(crate) fn show(ui: &mut Ui, terminal: &Terminal, receiving: &Receiving) {
    status(ui, receiving);
    let tokens: Arc<Tokens> = ui.tokens();
    let font = TextStyle::Monospace.resolve(ui.style());
    let text = ui.visuals().text_color();
    let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let rows = usize::try_from(terminal.row_count().get()).expect("the scrollback is far below usize::MAX");
    ScrollArea::both()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(ui, height, rows, |ui, range| {
            for at in range {
                let at = u32::try_from(at).expect("a row index is below the row count");
                let runs = terminal.runs(Index::new(at));
                ui.label(line(&runs, &tokens, (&font, text)));
            }
        });
}

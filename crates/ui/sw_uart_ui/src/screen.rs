//! The screen: the terminal's rows, scrollback first, in monospace with the colours the device gave, kept at the
//! newest row while the person doesn't scroll up.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, ScrollArea, TextStyle, Ui};
use std::sync::Arc;
use sw_uart::terminal::{Ink, Run, Terminal};
use ve_theme::Tokens;
use ve_theme::UiExt as _;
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

/// Draws the rows of `terminal`.
pub(crate) fn show(ui: &mut Ui, terminal: &Terminal) {
    let tokens: Arc<Tokens> = ui.tokens();
    let font = TextStyle::Monospace.resolve(ui.style());
    let text = ui.visuals().text_color();
    let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    if terminal.rows().iter().all(String::is_empty) {
        ui.muted_label("Nothing received yet").on_hover_text("What the port receives shows here");
    }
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

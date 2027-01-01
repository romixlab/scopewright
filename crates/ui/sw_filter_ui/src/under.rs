//! What stands under the line of a filter for a click: texts to begin with, and every name there is.

use crate::complete::Name;
use crate::line::FilterLine;
use egui::{RichText, ScrollArea, Ui};
use ve_theme::{Tip, UiExt as _};

/// The height of the list of all names, in points; it scrolls.
const NAMES_HEIGHT_MAX: f32 = 200.0;

impl FilterLine {
    /// Draws `texts` that are filters here, each written by a click.
    pub fn examples(&mut self, ui: &mut Ui, texts: &[String]) {
        if texts.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.muted_label("Such as");
            for text in texts {
                let example = ui.link(RichText::new(text).monospace());
                let example = Tip::new("An example").text("A click writes it in place of the text.").show(example);
                if example.clicked() {
                    self.write(text.clone());
                }
            }
        });
    }

    /// Draws every name of `names` under a fold, each written at the end of the text by a click.
    pub fn names(&mut self, ui: &mut Ui, names: &[Name]) {
        let header = format!("Fields to filter by ({})", names.len());
        let (header, clicked) = ve_basics::fold_rest(ui, "sw_filter_ui-names", header, |ui| {
            let mut clicked = None;
            ScrollArea::vertical().max_height(NAMES_HEIGHT_MAX).show(ui, |ui| {
                for name in names {
                    let row = ui.horizontal(|ui| {
                        let row = ui.link(RichText::new(&name.text).monospace());
                        ui.muted_label(&name.about);
                        row
                    });
                    let tip = Tip::new(name.text.as_str()).text("A click writes it at the end of the text.");
                    if tip.show(row.inner).clicked() {
                        clicked = Some(name.text.clone());
                    }
                }
            });
            clicked
        });
        Tip::new("Fields to filter by")
            .text("Shows or hides the names that a filter of this lane takes")
            .show(header);
        if let Some(name) = clicked.flatten() {
            let typed = self.typed().trim_end();
            let text = if typed.is_empty() { name } else { format!("{typed} {name}") };
            self.write(text);
        }
    }
}

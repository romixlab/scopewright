//! The lines under a plot: what it does not show, and a read that failed.

use super::PlotView;
use super::read::Scene;
use super::words;
use egui::Ui;
use eventfull_dataset_view::Side;
use ve_theme::Tip;

/// The notes under the plot before the rest goes under a fold.
const NOTES: usize = 3;

impl PlotView {
    /// What the plot does not show, in sentences.
    pub(super) fn notes_of(&self, scene: &Scene) -> Vec<String> {
        let plot = &scene.plot;
        let rows = scene.tables.all().map(|table| table.source.row_count().get()).fold(0, u64::saturating_add);
        let mut notes = Vec::new();
        if rows == 1 {
            notes.push(words::ONE_ROW.to_owned());
        }
        let curves = |side: Side| scene.spec.curves.iter().filter(|curve| curve.side == side).count() as u64;
        let axes = [
            (Some(&plot.left), rows.saturating_mul(curves(Side::Left))),
            (plot.right.as_ref(), rows.saturating_mul(curves(Side::Right))),
            (Some(&plot.bottom), rows),
        ];
        for (axis, cells) in axes {
            let Some(axis) = axis else {
                continue;
            };
            notes.extend(words::all_missing(axis, cells));
            notes.extend(words::left_out(axis));
        }
        notes.extend(self.left_out.iter().cloned());
        notes
    }

    /// The lines under the plot: a read that failed, then `notes`.
    pub(super) fn notes_ui(&mut self, ui: &mut Ui, notes: Vec<String>) {
        let failed = self.reads.failed.clone();
        self.notes_changed(ui, usize::from(failed.is_some()) + notes.len().min(NOTES + 1));
        if let Some(why) = failed {
            ui.horizontal(|ui| {
                ui.label(format!("The table can't be read: {why}."));
                let button = Tip::new("Read again").text("Reads the points of the plot once more.").show(ui.button("Read again"));
                if button.clicked() {
                    self.reads.again();
                }
            });
        }
        let rest = notes.len().saturating_sub(NOTES);
        for note in notes.iter().take(NOTES) {
            ui.label(note);
        }
        if rest > 0 {
            ve_basics::fold_rest(ui, "plot-notes", format!("{rest} more notes"), |ui| {
                for note in notes.iter().skip(NOTES) {
                    ui.label(note);
                }
            });
        }
    }

    /// Keeps room for `lines` notes from the next frame on; while the plot is pressed it keeps its own.
    fn notes_changed(&mut self, ui: &Ui, lines: usize) {
        if self.notes != lines && !self.is_pressed {
            self.notes = lines;
            ui.ctx().request_repaint();
        }
    }
}

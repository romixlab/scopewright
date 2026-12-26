//! A table as it opens: its plot above its rows.

use super::RowsView;
use crate::open::OpenTable;
use crate::plot::PlotView;
use crate::reading::Reader;
use egui::Ui;
use ve_theme::split::{Split, SplitState};
use ve_theme::{ActionButton, Tokens};

/// The share of the plot before the person moves the split.
const PLOT_SHARE: f32 = 0.55;

/// What a tile leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Folded {
    Nothing,
    Plot,
    Rows,
}

/// A table as it opens: its plot above its rows. The line between them is dragged, and either can be folded away.
pub struct TableTile {
    plot: PlotView,
    rows: RowsView,
    split: SplitState,
    folded: Folded,
}

impl TableTile {
    /// `table`, with the plot that its columns' roles choose.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self {
            plot: PlotView::new(reader.clone(), table.clone()),
            rows: RowsView::new(reader, table),
            split: SplitState::default(),
            folded: Folded::Nothing,
        }
    }

    /// Shows `table` in the place of the one before: the plot keeps what it shows as far as the columns allow, the rows start
    /// at the first.
    pub fn set_table(&mut self, reader: Reader, table: OpenTable) {
        self.plot.set_table(table.clone());
        self.rows = RowsView::new(reader, table);
    }

    /// The plot.
    pub fn plot(&mut self) -> &mut PlotView {
        &mut self.plot
    }

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.folds(ui);
        match self.folded {
            Folded::Plot => self.rows.ui(ui),
            Folded::Rows => self.plot.ui(ui),
            Folded::Nothing => {
                let tokens = Tokens::of_ui(ui);
                // Each keeps room for its heads and a few rows, or for its axes.
                let least_points = tokens.chrome.panel_header * 3.0;
                let id = ui.id().with("table split");
                let (plot, rows) = (&mut self.plot, &mut self.rows);
                Split::vertical(id)
                    .names("the plot", "the rows")
                    .default_ratio(PLOT_SHARE)
                    .min_sizes(least_points, least_points)
                    .show(ui, &mut self.split, |ui| plot.ui(ui), |ui| rows.ui(ui));
            }
        }
    }

    /// The two buttons that fold the plot and the rows. One of the two always shows.
    fn folds(&mut self, ui: &mut Ui) {
        let sides = [
            (Folded::Plot, "the plot", "The rows are folded. Show them first: one of the two stays."),
            (Folded::Rows, "the rows", "The plot is folded. Show it first: one of the two stays."),
        ];
        ui.horizontal(|ui| {
            for (side, name, why_not) in sides {
                let is_folded = self.folded == side;
                let button = if is_folded {
                    ActionButton::new(format!("Show {name}"), "Puts both in the tile again.")
                } else {
                    ActionButton::new(format!("Fold {name}"), "Gives the whole tile to the other.")
                };
                let off = (!is_folded && self.folded != Folded::Nothing).then_some(why_not);
                if ui.add(button.disabled_because(off)).clicked() {
                    self.folded = if is_folded { Folded::Nothing } else { side };
                }
            }
        });
    }
}

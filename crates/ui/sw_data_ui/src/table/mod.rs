//! A table in a tile: its rows, and above them its plot (DATA-4).

use crate::open::OpenTable;
use crate::plot::PlotView;
use crate::reading::Reader;
use egui::Ui;

/// The rows of a table. Its picks are the [Picked](crate::Picked) of the table, shared with its plot.
pub struct RowsView {
    table: OpenTable,
}

impl RowsView {
    /// The rows of `table`, read through `reader`.
    pub fn new(_reader: Reader, table: OpenTable) -> Self {
        Self { table }
    }

    /// A frame of the rows in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(self.table.name());
    }
}

/// A table as it opens: its plot above its rows.
pub struct TableTile {
    plot: PlotView,
    rows: RowsView,
}

impl TableTile {
    /// `table`, with the plot that its columns' roles choose.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self {
            plot: PlotView::new(reader.clone(), table.clone()),
            rows: RowsView::new(reader, table),
        }
    }

    /// The plot.
    pub fn plot(&mut self) -> &mut PlotView {
        &mut self.plot
    }

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.plot.ui(ui);
        self.rows.ui(ui);
    }
}

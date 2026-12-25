//! Limits as lines in a plot, as marks beside rows and in words (DATA-10).

use crate::open::OpenTable;
use crate::reading::{Reader, Reading};
use egui::{Painter, Rect};
use eventfull_dataset::RowIndex;
use eventfull_dataset_view::{Limits, Outside, Plot};

/// Draws the limits and masks of `limits` that `plot` shows, over the plot's `area` on the screen: a line for each limit
/// of a column on its axis, the edges of each mask over the columns drawn. What is off the axes is not drawn. The plot
/// view calls it after its curves, each frame.
pub fn lines(_painter: &Painter, _area: Rect, _plot: &Plot, _limits: &Limits) {}

/// The limits of a table checked against its rows, and again as it grows.
pub struct Checked {
    table: OpenTable,
    reading: Reading<Outside>,
    outside: Option<Outside>,
}

impl Checked {
    /// Checks the limits of `table` through `reader`; a table without any is never read.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self { table, reading: Reading::new(reader), outside: None }
    }

    /// Takes what was read since the last call; call it once a frame. Never waits.
    pub fn poll(&mut self) {
        if self.table.limits.is_empty() || self.reading.is_reading() || self.outside.is_some() {
            return;
        }
        // TODO(DATA-10): read the table.
    }

    /// `2 of 24 outside`, for a line of the list and the foot of a tile; `None` for a table without limits, and before
    /// it was read.
    pub fn words(&self) -> Option<String> {
        self.outside.as_ref().map(ToString::to_string)
    }

    /// Why `row` is outside, in words for its mark: `gain above 6 dB`. `None` for a row inside, one not checked, and
    /// before the table was read.
    pub fn why_outside(&self, _row: RowIndex) -> Option<String> {
        None
    }
}

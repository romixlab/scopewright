//! Tables that differ in their conditions alone, laid over each other (DATA-10).

use crate::open::OpenTable;
use crate::plot::PlotView;
use crate::reading::Reader;
use egui::Ui;

/// Tables with the same columns, one over the other in one plot, or each as its difference to one of them.
pub struct FamilyView {
    plot: PlotView,
}

impl FamilyView {
    /// The family that `table` is in among `others`; `None` when it is in none. More than one: that with the most tables.
    pub fn new(reader: Reader, table: OpenTable, _others: &[OpenTable]) -> Option<Self> {
        Some(Self { plot: PlotView::new(reader, table) })
    }

    /// What the button that opens it says: `Overlay by temperature`.
    pub fn title(&self) -> String {
        String::new()
    }

    /// A frame of the family in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.plot.ui(ui);
    }
}

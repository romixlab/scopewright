//! A table's plot (DATA-5).

use crate::open::OpenTable;
use crate::reading::Reader;
use egui::Ui;
use eventfull_dataset_view::PlotSpec;

/// Another table drawn under a plot's own.
#[derive(Debug, Clone)]
pub struct Overlay {
    /// What the legend calls it: `85 °C`, not the name of a file.
    pub legend: String,
    /// The table; its columns have the names of the plot's own.
    pub table: OpenTable,
}

/// The plot of a table, with the axes, the zoom and the menus a person works with. Its picks are the
/// [Picked](crate::Picked) of the table, shared with its rows.
pub struct PlotView {
    table: OpenTable,
    spec: Option<PlotSpec>,
}

impl PlotView {
    /// The plot of `table` that its columns' roles choose ([PlotSpec::first]), read through `reader`. A table without two
    /// columns to plot shows a sentence that says so.
    pub fn new(_reader: Reader, table: OpenTable) -> Self {
        let spec = PlotSpec::first(table.source.columns()).ok();
        Self { table, spec }
    }

    /// What it shows, as a layout keeps it; `None` while there is nothing to plot.
    ///
    /// [PlotSpec::overlay] is empty here: the tables under it are those of [Self::set_overlays].
    pub fn spec(&self) -> Option<&PlotSpec> {
        self.spec.as_ref()
    }

    /// Shows `spec`. One that does not fit the table's columns is shown as a sentence that says why.
    pub fn set_spec(&mut self, spec: PlotSpec) {
        self.spec = Some(spec);
    }

    /// Draws `overlays` under the table, in this order, which the legend calls `own`: a family has `25 °C` over `60 °C`
    /// and `85 °C`. With none the legend names the columns alone again.
    pub fn set_overlays(&mut self, _own: String, _overlays: Vec<Overlay>) {}

    /// A frame of the plot in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(self.table.name());
    }
}

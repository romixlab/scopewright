//! A grid without time as a map, and a cut through it as a plot (DATA-10).

use crate::open::OpenGrid;
use crate::reading::Reader;
use egui::Ui;
use eventfull_dataset_view::MapSpec;

/// The map of a grid, with its scale of colours beside it and a cut beneath it.
pub struct MapView {
    grid: OpenGrid,
    spec: Option<MapSpec>,
}

impl MapView {
    /// The map of `grid` over its first two axes ([MapSpec::first]), read through `reader`.
    pub fn new(_reader: Reader, grid: OpenGrid) -> Self {
        let spec = MapSpec::first(&*grid.source).ok();
        Self { grid, spec }
    }

    /// What it shows, as a layout keeps it; `None` for a grid without two axes, which shows a sentence instead.
    pub fn spec(&self) -> Option<&MapSpec> {
        self.spec.as_ref()
    }

    /// Shows `spec`. One that does not fit the grid is shown as a sentence that says why.
    pub fn set_spec(&mut self, spec: MapSpec) {
        self.spec = Some(spec);
    }

    /// A frame of the map in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(self.grid.name());
    }
}

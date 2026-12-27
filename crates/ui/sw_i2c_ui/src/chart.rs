//! The registers read on a timer: the time between reads, the values of the last minute, the gaps.
//! It draws nothing yet: I2C-6.

use crate::bus::TileBus;
use egui::Ui;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Chart;

impl Chart {
    /// Takes the answers of this frame and draws it.
    pub(crate) const fn ui(&mut self, _ui: &mut Ui, _bus: &mut TileBus) {}
}

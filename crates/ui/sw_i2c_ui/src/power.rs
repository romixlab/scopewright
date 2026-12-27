//! The level, the pull-ups, the speed, and the button that turns the bus on and scans it.
//! It draws nothing yet: I2C-4.

use crate::bus::TileBus;
use egui::Ui;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Power;

impl Power {
    /// Takes the answers of this frame and draws it.
    pub(crate) const fn ui(&mut self, _ui: &mut Ui, _bus: &mut TileBus) {}
}

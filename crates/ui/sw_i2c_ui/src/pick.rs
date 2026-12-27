//! The choice of the picked chip's register map: of the app, of the project, on this PC, or none.
//! It draws nothing yet: I2C-5.

use crate::bus::TileBus;
use egui::Ui;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Pick;

impl Pick {
    /// Takes the answers of this frame and draws it.
    pub(crate) const fn ui(&mut self, _ui: &mut Ui, _bus: &mut TileBus) {}
}

//! Bytes of the grid given a name and a form, kept as a register of one's own map.
//! It draws nothing yet: I2C-5.

use crate::bus::TileBus;
use egui::Ui;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Naming;

impl Naming {
    /// Takes the answers of this frame and draws it.
    pub(crate) const fn ui(&mut self, _ui: &mut Ui, _bus: &mut TileBus) {}
}

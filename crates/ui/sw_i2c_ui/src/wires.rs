//! The bus drawn as two wires with its pull-ups, its level and the chips that answered; a list in a narrow tile.
//! It draws nothing yet: I2C-4.

use crate::bus::TileBus;
use egui::Ui;

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Wires;

impl Wires {
    /// Takes the answers of this frame and draws it.
    pub(crate) const fn ui(&mut self, _ui: &mut Ui, _bus: &mut TileBus) {}
}

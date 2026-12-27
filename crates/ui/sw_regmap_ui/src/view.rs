//! The editor's drawing: the registers with their values, and the room of the one picked beside or below them.

use crate::editor::RegisterEditor;
use egui::{Response, Separator, Ui};
use std::sync::Arc;
use sw_regmap::ChipRegister;
use ve_device::{PanelButton, Section, State, sign};

/// Width of the list of registers, in points.
const LIST_WIDTH: f32 = 270.0;
/// Most height of the list above the register picked, in points.
const LIST_HEIGHT: f32 = 260.0;
/// Room of the line between the list and the register picked, in points.
const DIVIDER: f32 = 1.0;

/// What a panel adds to the detail of the register picked.
pub(crate) type Beside<'a> = &'a mut dyn FnMut(&mut Ui, &ChipRegister);

/// Read all of a chip whose register map is not there, off because of `why`: it keeps the place of
/// [RegisterEditor::read_all_button], so that nothing beside it moves once the map is read.
pub fn read_all_off(ui: &mut Ui, why: &str) {
    read_all(ui, State::not_now(why));
}

fn read_all(ui: &mut Ui, state: State) -> Response {
    let about = "Reads every register of the chip once. Registers that follow each other may be read in one transfer";
    ui.add(PanelButton::new("Read all", about).state(state))
}

impl RegisterEditor {
    /// From this width on, in points, the list stands beside the register picked and both scroll in the height there
    /// is. Under it the list stands above.
    pub const WIDE_MIN: f32 = 560.0;

    /// Draws the registers and takes what the person asks for; the panel then sends [Self::take_request].
    pub fn ui(&mut self, ui: &mut Ui) {
        self.ui_with(ui, &mut |_, _| ());
    }

    /// As [Self::ui], with what `beside` draws in the detail of the register picked, between its value and its bits:
    /// the place of a control of the panel's own, such as reading again on a timer.
    pub fn ui_with(&mut self, ui: &mut Ui, beside: &mut dyn FnMut(&mut Ui, &ChipRegister)) {
        self.chip(ui);
        self.body_with(ui, beside);
    }

    /// As [Self::ui_with], without the line of the chip's name: for a panel that draws its own with
    /// [Self::read_all_button].
    pub fn body_with(&mut self, ui: &mut Ui, beside: &mut dyn FnMut(&mut Ui, &ChipRegister)) {
        if ui.available_width() < Self::WIDE_MIN {
            self.list(ui, LIST_HEIGHT);
            ui.separator();
            return self.detail(ui, beside);
        }
        ui.horizontal_top(|ui| {
            // the lines over the sections reach the divider; within the sections the spacing is the usual one
            let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing);
            ui.vertical(|ui| {
                ui.set_width(LIST_WIDTH);
                ui.spacing_mut().item_spacing = spacing;
                self.list(ui, f32::INFINITY);
            });
            ui.add(Separator::default().spacing(DIVIDER));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = spacing;
                self.detail(ui, beside);
            });
        });
    }

    /// Read all, which reads every register of the chip once.
    pub fn read_all_button(&mut self, ui: &mut Ui) {
        let state = match (self.chip_state(), self.left()) {
            (State::Ready, 0) => State::Ready,
            (State::Ready, left) => State::busy(format!("{left} left")),
            (state, _) => state,
        };
        if read_all(ui, state).clicked() {
            self.read_all();
        }
    }

    /// The chip's name and Read all.
    fn chip(&mut self, ui: &mut Ui) {
        let map = Arc::clone(self.map());
        Section::new(sign::CHIP, &map.chip).show_with(ui, |ui| self.read_all_button(ui), |_| ());
    }
}

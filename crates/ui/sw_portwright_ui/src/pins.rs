//! The Pins panel (PWR-3).

use crate::board::BOARD;
use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::pins::Pins;
use ve_device::BoardPicture;

sw_panels::role_panel! {
    kind: "portwright-pins",
    title: "Pins",
    about: "The board with what each pin carries: data path, orientation, SBU owner, header, I/O voltage.",
    traits: [("portwright_api", "Sbu"), ("portwright_api", "Vio")],
    view: PinsView,
}

/// What the person asked for.
enum Ask {}

/// The Pins panel.
#[derive(Default)]
struct PinsView;

impl DeviceView for PinsView {
    type Model = Pins;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Pins>) -> Vec<Ask> {
        // TODO(PWR-3): the panel of the mockup pins.
        device.card("Pins").show(ui, |ui| {
            let board = match &*BOARD {
                Ok(board) => board,
                Err(why) => {
                    ve_theme::props::notice(ui, ve_theme::Tone::Crit, why);
                    return;
                }
            };
            let _shown = BoardPicture::new("Portwright", "The dongle from above, its plug to the left.", board).show(ui);
        });
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Pins>, ask: Ask) {
        match ask {}
    }
}

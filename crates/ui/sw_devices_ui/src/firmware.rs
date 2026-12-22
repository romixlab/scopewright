//! The Firmware panel (DEV-4).

use egui::Ui;
use sw_dfu::Firmware;
use sw_panels::{DevicePanel, DeviceView};

sw_panels::role_panel! {
    kind: "device-firmware",
    title: "Firmware",
    about: "The running firmware and its update, one device after another.",
    traits: [("portwright_api", "Dfu")],
    view: FirmwareView,
}

/// What the person asked for.
enum Ask {}

/// The Firmware panel.
#[derive(Default)]
struct FirmwareView;

impl DeviceView for FirmwareView {
    type Model = Firmware;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Firmware>) -> Vec<Ask> {
        // TODO(DEV-4): the panel of the mockup device.
        device.card("Firmware").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Firmware>, ask: Ask) {
        match ask {}
    }
}

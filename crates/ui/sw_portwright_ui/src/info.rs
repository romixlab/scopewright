//! The Device panel (DEV-2).

use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::info::Info;

sw_panels::role_panel! {
    kind: "portwright-info",
    title: "Device",
    about: "Firmware, board, last reset, label and counters of a Portwright.",
    traits: [("portwright_api", "Device")],
    view: InfoView,
}

/// What the person asked for.
enum Ask {}

/// The Device panel.
#[derive(Default)]
struct InfoView;

impl DeviceView for InfoView {
    type Model = Info;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Info>) -> Vec<Ask> {
        // TODO(DEV-2): the panel of the mockup device.
        device.card("Device").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Info>, ask: Ask) {
        match ask {}
    }
}

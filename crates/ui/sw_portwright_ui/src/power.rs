//! The Power panel (PWR-1).

use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::power::Power;

sw_panels::role_panel! {
    kind: "portwright-power",
    title: "Power",
    about: "VBUS of the plug and of the header, and the relay: switch, cycle, pulse.",
    traits: [("portwright_api", "Plug"), ("portwright_api", "Header")],
    view: PowerView,
}

/// What the person asked for.
enum Ask {}

/// The Power panel.
#[derive(Default)]
struct PowerView;

impl DeviceView for PowerView {
    type Model = Power;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Power>) -> Vec<Ask> {
        // TODO(PWR-1): the panel of the mockup power.
        device.card("Power").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Power>, ask: Ask) {
        match ask {}
    }
}

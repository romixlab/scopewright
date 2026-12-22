//! The USB PD panel (PWR-4).

use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::pd::Pd;

sw_panels::role_panel! {
    kind: "portwright-pd",
    title: "USB PD",
    about: "What the plug offers as a source, and the contract with the device.",
    traits: [("portwright_api", "PlugPd")],
    view: PdView,
}

/// What the person asked for.
enum Ask {}

/// The USB PD panel.
#[derive(Default)]
struct PdView;

impl DeviceView for PdView {
    type Model = Pd;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Pd>) -> Vec<Ask> {
        // TODO(PWR-4): the panel of the mockup pd.
        device.card("USB PD").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Pd>, ask: Ask) {
        match ask {}
    }
}

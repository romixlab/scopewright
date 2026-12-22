//! The Inputs panel (TL-2).

use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::inputs::Inputs;

sw_panels::role_panel! {
    kind: "portwright-inputs",
    title: "Inputs",
    about: "The button and what a press does, the switch, the USB hub and the SWD session.",
    traits: [("portwright_api", "Inputs"), ("portwright_api", "Hub"), ("portwright_api", "Swd")],
    view: InputsView,
}

/// What the person asked for.
enum Ask {}

/// The Inputs panel.
#[derive(Default)]
struct InputsView;

impl DeviceView for InputsView {
    type Model = Inputs;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Inputs>) -> Vec<Ask> {
        // TODO(TL-2): the panel of the mockup small.
        device.card("Inputs").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Inputs>, ask: Ask) {
        match ask {}
    }
}

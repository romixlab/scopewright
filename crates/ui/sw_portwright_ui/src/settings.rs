//! The Settings panel (DEV-3).

use egui::Ui;
use sw_panels::{DevicePanel, DeviceView};
use sw_portwright::settings::Settings;

sw_panels::role_panel! {
    kind: "portwright-settings",
    title: "Settings",
    about: "What the dongle does at its start, kept over a power cycle.",
    traits: [("portwright_api", "Settings")],
    view: SettingsView,
}

/// What the person asked for.
enum Ask {}

/// The Settings panel.
#[derive(Default)]
struct SettingsView;

impl DeviceView for SettingsView {
    type Model = Settings;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Settings>) -> Vec<Ask> {
        // TODO(DEV-3): the panel of the mockup device.
        device.card("Settings").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Settings>, ask: Ask) {
        match ask {}
    }
}

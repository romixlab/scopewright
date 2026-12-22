//! The Log panel (LOG-1).

use egui::Ui;
use sw_log::log::Log;
use sw_panels::{DevicePanel, DeviceView};

sw_panels::role_panel! {
    kind: "device-log",
    title: "Log",
    about: "The lines a device logs, with level and source.",
    traits: [("ww_log", "LogDefmt")],
    view: LogView,
}

/// What the person asked for.
enum Ask {}

/// The Log panel.
#[derive(Default)]
struct LogView;

impl DeviceView for LogView {
    type Model = Log;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Log>) -> Vec<Ask> {
        // TODO(LOG-1): the panel of the mockup device.
        device.card("Log").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Log>, ask: Ask) {
        match ask {}
    }
}

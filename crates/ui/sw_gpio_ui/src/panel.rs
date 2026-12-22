//! The GPIO panel of one bank (GPIO-1).

use egui::Ui;
use sw_gpio::bank::Bank;
use sw_panels::{DevicePanel, DeviceView};

sw_panels::role_panel! {
    kind: "gpio-bank",
    title: "GPIO",
    about: "The pins of one bank: mode, level, pull and speed, read and set.",
    traits: [("ww_gpio", "Bank")],
    view: BankView,
}

/// What the person asked for.
enum Ask {}

/// The GPIO panel.
#[derive(Default)]
struct BankView;

impl DeviceView for BankView {
    type Model = Bank;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Bank>) -> Vec<Ask> {
        // TODO(GPIO-1): the panel of the mockup pins.
        device.card("GPIO").show(ui, |_ui| {});
        Vec::new()
    }

    fn send(_device: &mut DevicePanel<Bank>, ask: Ask) {
        match ask {}
    }
}

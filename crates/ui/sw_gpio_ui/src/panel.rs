//! The GPIO panel of one bank (GPIO-1): a row per pin with its mode, pull, drive and level, and the speed of the edges
//! under them.
//!
//! `draw` draws the [Bank] and collects what the person asked for, `send` sends each to the device. A control moves
//! only when the device has answered.

use crate::levels::Levels;
use crate::request::{Ask, Set};
use crate::rows::{COLUMNS, NAME, Row};
use egui::Ui;
use sw_device_panels::{DevicePanel, DeviceView};
use sw_gpio::bank::{Bank, PINS_MAX};
use sw_panels::Failed;
use ve_device::{Number, Section, State, Value, row_with, sign};
use ww_gpio::{GpioError, Level};

sw_device_panels::role_panel! {
    kind: "gpio-bank",
    title: "GPIO",
    about: "The pins of one bank: mode, level, pull and speed, read and set.",
    traits: [("ww_gpio", "Bank")],
    view: BankView,
}

/// The GPIO panel; nothing is typed in it, so it keeps only what the live values were given.
#[derive(Default)]
struct BankView {
    levels: Levels,
}

impl DeviceView for BankView {
    type Model = Bank;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Bank>) -> Vec<Ask> {
        self.levels.give(ui.ctx(), device);
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            pins(ui, device, &mut asks);
            signals(ui, device, &mut asks);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Bank>, ask: Ask) {
        let Some(request) = ask.request() else { return };
        let done = ask.done();
        let pin = format!("{}.pin[{}]", device.place().path, ask.pin.get());
        match ask.set {
            Set::Mode(mode) => device.send(request, move |device| async move {
                device.ask::<_, (), GpioError>(&format!("{pin}.set_mode"), &(mode, None::<Level>)).await?;
                Ok::<_, Failed>(done)
            }),
            Set::Pull(pull) => device.send(request, move |device| async move {
                device.write::<_, GpioError>(&format!("{pin}.pull"), &pull).await?;
                Ok::<_, Failed>(done)
            }),
            Set::Drive(level) => device.send(request, move |device| async move {
                device.call::<_, ()>(&format!("{pin}.set_output_level"), &level).await?;
                Ok::<_, Failed>(done)
            }),
            Set::Speed(speed) => device.send(request, move |device| async move {
                device.write::<_, GpioError>(&format!("{pin}.speed"), &speed).await?;
                Ok::<_, Failed>(done)
            }),
        }
    }
}

/// The rows of the bank, in the order of its pins.
fn table(device: &DevicePanel<Bank>) -> impl Iterator<Item = Row<'_>> {
    device.model().pins.iter().enumerate().map(|(line, (at, pin))| Row::new(device, line, *at, pin))
}

/// Each pin with its mode, pull, drive and level.
fn pins(ui: &mut Ui, device: &DevicePanel<Bank>, asks: &mut Vec<Ask>) {
    let bank = device.model();
    let name = capitalised(bank.name.as_deref().unwrap_or("pins"));
    Section::new(sign::PINS, &name).columns(&COLUMNS).state(device.state()).show(ui, |ui| {
        if bank.pins.is_empty() {
            let text = if device.state() == State::Ready {
                "This bank has no pins."
            } else {
                "The pins are not read yet."
            };
            ui.weak(text);
        }
        for row in table(device) {
            row.show(ui, asks);
        }
        if bank.pins.len() >= PINS_MAX {
            ui.weak(format!("At most {PINS_MAX} pins are shown."));
        }
    });
}

/// The voltage of a high, and how fast each pin's output changes.
fn signals(ui: &mut Ui, device: &DevicePanel<Bank>, asks: &mut Vec<Ask>) {
    Section::new(sign::GEAR, "Signals").fact("how high and how fast an output goes").show(ui, |ui| {
        let about = "The voltage of a high. It is one for all pins of the bank.";
        let volts = Number::volts(io_level(device.model()));
        row_with(ui, "high", NAME, |ui| ui.add(Value::new("signal level", about, volts).state(device.state())));
        for row in table(device) {
            row.show_speed(ui, asks);
        }
    });
}

/// The signal level of `bank` in volts, when it has one and it is on.
fn io_level(bank: &Bank) -> Option<f64> {
    let [level] = bank.io_levels() else { return None };
    let millivolts = f64::from(level.get());
    (millivolts > 0.0).then_some(millivolts / 1_000.0)
}

/// `name` with a capital first letter, as the head of a section has it.
fn capitalised(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

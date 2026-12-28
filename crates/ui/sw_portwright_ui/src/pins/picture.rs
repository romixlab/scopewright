//! The board from above and the plug from its front, each contact in the colour of what it carries.

use super::copper::power_and_data;
use super::{Ask, DATA, ORIENTATION, sbu_said};
use crate::board::{BOARD, HEADER, PLUG, contact_tone, header_io_tone, part, plug_tone, sbu_tone};
use egui::Ui;
use portwright_api::{CcPull, CcState, DataPath, Orientation, SbuFunction};
use sw_device_panels::DevicePanel;
use sw_pcb::{Carries, Pin};
use sw_pcb_ui::Drawn;
use sw_portwright::pins::Pins;
use ve_device::{BoardPicture, Choice, Copper, Number, PlugContact, PlugFront, Section, Value, WordSwitch, block, row, sign};

/// The parts with a name in the picture, besides the plug and the header.
const MCU: &str = "U201";
const RECEPTACLE: &str = "J401";

/// The copper from the plug's SBU contacts to the microcontroller, in millimetres on the board.
const SBU1_WIRE: [[f32; 2]; 6] = [
    [7.0, 17.667],
    [10.0, 17.667],
    [10.0, 15.833],
    [16.333, 15.833],
    [16.333, 19.0],
    [20.0, 19.0],
];
const SBU2_WIRE: [[f32; 2]; 6] = [
    [7.0, 18.167],
    [9.5, 18.167],
    [9.5, 15.333],
    [16.833, 15.333],
    [16.833, 19.667],
    [20.0, 19.667],
];
/// The copper from H1 and H2 to the microcontroller.
const H1_WIRE: [[f32; 2]; 4] = [[26.88, 2.667], [26.88, 7.333], [22.333, 7.333], [22.333, 17.333]];
const H2_WIRE: [[f32; 2]; 4] = [[29.42, 2.667], [29.42, 8.0], [23.0, 8.0], [23.0, 17.333]];
/// What the SBU pins are while nothing has them.
const FREE: &str = "Free: high impedance.";
/// How large the board is drawn, points a millimetre: at least and at most. Between them it has the width of the tile.
const SCALES: (f32, f32) = (6.0, 12.0);
/// The room of the frame around the picture, points.
const FRAME: f32 = 2.0;
/// How wide the copper of a signal is drawn, points.
const SIGNAL: f32 = 1.4;

/// The sides of the plug in the order they are offered: what it is called and what it means.
const SIDES: [(Orientation, &str, &str); 3] = [
    (
        Orientation::Auto,
        "auto",
        "Follows the side an SWD session finds the device on. Everything else takes the normal side.",
    ),
    (Orientation::Normal, "normal", "SBU1 is wire 1."),
    (Orientation::Swapped, "swapped", "SBU2 is wire 1."),
];

/// The board from above.
pub(super) fn board(ui: &mut Ui, device: &DevicePanel<Pins>) {
    block(ui, |ui| match &*BOARD {
        Ok(board) => drawn(ui, device, board),
        Err(why) => {
            ve_theme::props::notice(ui, ve_theme::Tone::Crit, why);
        }
    });
}

fn drawn(ui: &mut Ui, device: &DevicePanel<Pins>, board: &Drawn) {
    let pins = device.model();
    let (sbu, header) = (sbu_tone(pins), header_io_tone(pins));
    let signals = [
        Copper { path: &SBU1_WIRE, tone: sbu, width: SIGNAL },
        Copper { path: &SBU2_WIRE, tone: sbu, width: SIGNAL },
        Copper { path: &H1_WIRE, tone: header, width: SIGNAL },
        Copper { path: &H2_WIRE, tone: header, width: SIGNAL },
    ];
    let copper: Vec<_> = power_and_data(pins).into_iter().chain(signals).collect();
    let header_pins: &[Pin] = part(HEADER).map_or(&[], |header| &header.pins);
    let names: Vec<&str> = header_pins.iter().map(|pin| pin.name.as_str()).collect();
    let (word, note) = chip_words(pins.sbu);
    let (least, most) = SCALES;
    let scale = ((ui.available_width() - FRAME) / board.board().bounds().width()).clamp(least, most);
    let shown = BoardPicture::new("Portwright", "The dongle from above, its plug to the left.", board.board())
        .contacts(|part, contact| contact_tone(pins, part, contact))
        .copper(&copper)
        .chip(MCU, sbu, word, note)
        .pin_names(HEADER, &names)
        .scale(scale)
        .state(device.state())
        .show(ui);
    let holds = format!("The plug’s SBU pins. {}", sbu_said(pins, device.missing("sbu.function"), FREE));
    let plug = "To the device. Its contacts stand below, seen from the front.";
    for (reference, now) in [(MCU, Some(holds.as_str())), (PLUG, Some(plug)), (RECEPTACLE, None)] {
        if let Some(part) = part(reference) {
            shown.part(ui, reference, &part.name, now.unwrap_or(&part.about));
        }
    }
    for pin in header_pins {
        shown.contact(ui, (HEADER, &pin.number), &pin.name, &pin.about);
    }
}

/// The words on the microcontroller while `function` has the SBU lines.
fn chip_words(function: Option<SbuFunction>) -> (&'static str, &'static str) {
    match function {
        None => ("MCU", "–"),
        Some(SbuFunction::Off) => ("MCU", "free"),
        Some(SbuFunction::Swd) => ("SWD", "holds"),
        Some(SbuFunction::Uart { .. }) => ("UART", "holds"),
        Some(SbuFunction::I2c) => ("I2C", "holds"),
        Some(SbuFunction::Gpio) => ("GPIO", "holds"),
        // the hub has the lines then, the microcontroller let them go
        Some(SbuFunction::Usb) => ("USB", "on the hub"),
        Some(SbuFunction::Can) => ("CAN", "holds"),
        Some(SbuFunction::Unknown(_)) => ("other", "holds"),
    }
}

/// The plug's contacts from the front, its side, and its USB data.
pub(super) fn plug(ui: &mut Ui, device: &DevicePanel<Pins>, asks: &mut Vec<Ask>) {
    let pins = device.model();
    let section = Section::new(sign::PLUG, "Plug, seen from its front");
    let section = if pins.is_turned() { section.fact("turned") } else { section };
    let (side, data) = section.show_with(
        ui,
        |ui| orientation(ui, device),
        |ui| {
            let held = sbu_said(pins, device.missing("sbu.function"), FREE);
            let side = |side: char| std::array::from_fn(|at| plug_contact(pins, &format!("{side}{}", at + 1), &held));
            PlugFront::new("Plug contacts", "The contacts in the colour of what they carry.", side('A'), side('B'))
                .turned(pins.is_turned())
                .state(device.state())
                .show(ui);
            let data = row(ui, "USB data", |ui| data_switch(ui, device));
            row(ui, "CC", |ui| {
                ui.add(Value::new("CC", CC_ABOUT, Number::text(pins.cc.map(cc_words), "")).quiet().state(device.state()));
            });
            data
        },
    );
    asks.extend(side);
    asks.extend(data);
}

/// The choice of the plug's side.
fn orientation(ui: &mut Ui, device: &DevicePanel<Pins>) -> Option<Ask> {
    let now = device.model().orientation;
    let picked = SIDES.iter().position(|(side, ..)| Some(*side) == now);
    let about = "Which SBU pin is wire 1. It counts from the next session on.";
    let choice = Choice::new("Orientation", about, picked).state(device.known(ORIENTATION));
    let choice = SIDES.iter().fold(choice, |choice, (_, name, about)| choice.item(name, about));
    let (side, ..) = SIDES.get(choice.show(ui).wanted?)?;
    Some(Ask::Orientation(*side))
}

fn data_switch(ui: &mut Ui, device: &DevicePanel<Pins>) -> Option<Ask> {
    let about = "The USB data lines from port 2 of the hub to the device. Cut, the device sees an unplug and keeps its power.";
    let on = device.model().data.map(|data| data == DataPath::Connected);
    let switch = WordSwitch::new("Data lines", about, on).words("connected", "cut").state(device.known(DATA));
    let on = switch.show(ui).wanted?;
    Some(Ask::Data(if on { DataPath::Connected } else { DataPath::Cut }))
}

/// The contact `number` of the plug; `held` says who has the SBU pins.
fn plug_contact<'a>(pins: &Pins, number: &str, held: &'a str) -> PlugContact<'a> {
    let Some(pin) = part(PLUG).and_then(|plug| plug.pin(number)) else {
        return PlugContact::unwired("–", "The drawing of the board does not have it.");
    };
    let drawn = match pin.carries {
        Carries::Ground => PlugContact::ground(&pin.name, &pin.about),
        Carries::Nothing => PlugContact::unwired(&pin.name, &pin.about),
        Carries::Sideband => PlugContact::new(&pin.name, held),
        Carries::Power | Carries::Data | Carries::Contract | Carries::Signal => PlugContact::new(&pin.name, &pin.about),
    };
    drawn.carries(plug_tone(pins, number))
}

/// What the value of the CC line tells, and what it does not.
const CC_ABOUT: &str = "What is on the plug’s CC line: a device that takes power (Rd), a cable chip or an accessory (Ra), a charger (Rp), \
     or nothing, which another source may look like too. Not known while the dongle has no pull of its own on the line, as with plug \
     VBUS off. It does not say which way round the plug sits.";

/// What is on the CC line. The plug has one CC contact, so which line it is tells nothing.
fn cc_words(cc: CcState) -> String {
    let on_it = match cc.pull {
        CcPull::Open => "nothing",
        CcPull::Rd => "device (Rd)",
        CcPull::Ra => "cable chip (Ra)",
        CcPull::Rp => "charger (Rp)",
        _ => "not known",
    };
    on_it.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plug_has_a_name_on_every_contact() {
        let names = |side: char| {
            (1..=12)
                .map(|at| plug_contact(&Pins::default(), &format!("{side}{at}"), "").name)
                .collect::<Vec<_>>()
        };
        let a = ["GND", "TX1", "TX1", "VB", "CC", "D+", "D−", "SBU1", "VB", "RX2", "RX2", "GND"];
        let b = ["GND", "TX2", "TX2", "VB", "VC", "pad", "pad", "SBU2", "VB", "RX1", "RX1", "GND"];
        assert_eq!((names('A'), names('B')), (a.to_vec(), b.to_vec()));
    }

    #[test]
    fn the_header_has_its_names_in_order() {
        let pins = &part(HEADER).expect("the header").pins;
        let names: Vec<&str> = pins.iter().map(|pin| pin.name.as_str()).collect();
        assert_eq!(names, ["H0", "H1", "H2", "H3", "3V", "G", "D+", "D−", "G", "VB", "R1", "R2"]);
    }
}

//! The board from above and the plug from its front, each contact in the colour of what it carries.

use super::copper::power_and_data;
use super::{Ask, DATA, ORIENTATION, sbu_said};
use crate::board::{BOARD, contact_tone, header_io_tone, plug_tone, sbu_tone};
use egui::Ui;
use portwright_api::{CcPolarity, CcPull, CcState, DataPath, Orientation, SbuFunction};
use sw_panels::DevicePanel;
use sw_portwright::pins::Pins;
use ve_device::{Board, BoardPicture, Choice, Copper, Number, PlugContact, PlugFront, Section, Value, WordSwitch, block, row, sign};

/// The header's pins in their order: the number of the contact, the short name, what it is for.
const HEADER: [(&str, &str, &str); 12] = [
    ("1", "H0", "3.3 V only: analog input or GPIO."),
    ("2", "H1", "At VIO: UART TX, SCL or GPIO."),
    ("3", "H2", "At VIO: UART RX, SDA or GPIO."),
    ("4", "H3", "At VIO: GPIO."),
    ("5", "3V", "3.3 V out, up to 300 mA."),
    ("6", "G", "Ground."),
    ("7", "D+", "USB data +, port 3 of the hub."),
    ("8", "D−", "USB data −, port 3 of the hub."),
    ("9", "G", "Ground."),
    ("10", "VB", "The computer’s VBUS, behind its own switch."),
    ("11", "R1", "One end of the relay contact."),
    ("12", "R2", "The other end of the relay contact."),
];

/// The plug's contacts A1 to A12: the name of the contact, the short name of what is on it.
const SIDE_A: [(&str, &str); 12] = [
    ("A1", "GND"),
    ("A2", "TX1"),
    ("A3", "TX1"),
    ("A4", "VB"),
    ("A5", "CC"),
    ("A6", "D+"),
    ("A7", "D−"),
    ("A8", "SBU1"),
    ("A9", "VB"),
    ("A10", "RX2"),
    ("A11", "RX2"),
    ("A12", "GND"),
];
/// The plug's contacts B1 to B12, as [SIDE_A].
const SIDE_B: [(&str, &str); 12] = [
    ("B1", "GND"),
    ("B2", "TX2"),
    ("B3", "TX2"),
    ("B4", "VB"),
    ("B5", "VC"),
    ("B6", "pad"),
    ("B7", "pad"),
    ("B8", "SBU2"),
    ("B9", "VB"),
    ("B10", "RX1"),
    ("B11", "RX1"),
    ("B12", "GND"),
];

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

fn drawn(ui: &mut Ui, device: &DevicePanel<Pins>, board: &Board) {
    let pins = device.model();
    let (sbu, header) = (sbu_tone(pins), header_io_tone(pins));
    let signals = [
        Copper { path: &SBU1_WIRE, tone: sbu, width: SIGNAL },
        Copper { path: &SBU2_WIRE, tone: sbu, width: SIGNAL },
        Copper { path: &H1_WIRE, tone: header, width: SIGNAL },
        Copper { path: &H2_WIRE, tone: header, width: SIGNAL },
    ];
    let copper: Vec<_> = power_and_data(pins).into_iter().chain(signals).collect();
    let names = HEADER.map(|(_, name, _)| name);
    let (word, note) = chip_words(pins.sbu);
    let (least, most) = SCALES;
    let scale = ((ui.available_width() - FRAME) / board.bounds().width()).clamp(least, most);
    let shown = BoardPicture::new("Portwright", "The dongle from above, its plug to the left.", board)
        .contacts(|part, contact| contact_tone(pins, part, contact))
        .copper(&copper)
        .chip("U201", sbu, word, note)
        .pin_names("J701", &names)
        .scale(scale)
        .state(device.state())
        .show(ui);
    let holds = format!("The plug’s SBU pins. {}", sbu_said(pins, device.missing("sbu.function"), FREE));
    shown.part(ui, "U201", "Microcontroller", &holds);
    shown.part(ui, "J501", "Plug", "To the device. Its contacts stand below, seen from the front.");
    let receptacle = "To the computer. Its SBU pins are the dongle’s own debug port, so a second dongle can flash this one.";
    shown.part(ui, "J401", "Receptacle", receptacle);
    for (contact, name, about) in HEADER {
        shown.contact(ui, ("J701", contact), name, about);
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
            let side = |contacts: [(&'static str, &'static str); 12]| contacts.map(|contact| plug_contact(pins, contact, &held));
            PlugFront::new("Plug contacts", "The contacts in the colour of what they carry.", side(SIDE_A), side(SIDE_B))
                .turned(pins.is_turned())
                .state(device.state())
                .show(ui);
            let data = row(ui, "USB data", |ui| data_switch(ui, device));
            row(ui, "CC", |ui| {
                let about = "What the device does with the plug’s CC line. It is known once USB Power Delivery runs.";
                ui.add(Value::new("CC", about, Number::text(pins.cc.map(cc_words), "")).quiet().state(device.state()));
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

/// One contact of the plug; `held` says who has the SBU pins.
fn plug_contact<'a>(pins: &Pins, (contact, name): (&str, &'static str), held: &'a str) -> PlugContact<'a> {
    let drawn = match name {
        "GND" => PlugContact::ground(name, "Ground."),
        "VB" => PlugContact::new(name, "VBUS, behind the plug’s switch and the meter."),
        "D+" | "D−" => PlugContact::new(name, "USB data, from port 2 of the hub."),
        "CC" => PlugContact::new(name, "Tells the device that a source is here, and carries USB Power Delivery."),
        "VC" => PlugContact::new(name, "VCONN, power for a cable’s chip; the dongle only measures it."),
        "SBU1" | "SBU2" => PlugContact::new(name, held),
        "pad" => PlugContact::unwired(name, "A test pad on the board, nothing more."),
        _ => PlugContact::unwired(name, "Not wired in the dongle."),
    };
    drawn.carries(plug_tone(pins, contact))
}

/// What pulls the CC line, and which of the two.
fn cc_words(cc: CcState) -> String {
    let pull = match cc.pull {
        CcPull::Open => "nothing",
        CcPull::Rd => "device (Rd)",
        CcPull::Ra => "cable chip (Ra)",
        CcPull::Rp => "source (Rp)",
        _ => "not known",
    };
    match cc.polarity {
        CcPolarity::Cc1 => format!("{pull} on CC1"),
        CcPolarity::Cc2 => format!("{pull} on CC2"),
        _ => pull.to_owned(),
    }
}

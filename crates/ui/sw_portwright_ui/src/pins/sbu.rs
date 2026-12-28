//! Who holds the SBU pins and the header's H1 and H2, and what frees them.

use super::{Ask, NO_SBU_USB, PULLUPS, RELEASE, RELEASE_IO, ROUTE_USB, sbu_said};
use egui::Ui;
use portwright_api::{HeaderFunction, SbuFunction};
use sw_device_panels::{DevicePanel, held_back};
use sw_portwright::pins::Pins;
use sw_portwright::words;
use ve_device::{Kind, Number, PanelButton, Pin, Section, State, Tile, Traces, Value, WordSwitch, row, row_with, sign};

/// Between two tiles, points.
const TILE_GAP: f32 = 4.0;
/// Between two things on the line of the wires, points.
const WIRE_GAP: f32 = 4.0;
/// The height of that line: its things are centred on it only while none is higher.
const WIRE_ROW: f32 = 24.0;
/// The room of a pin's name, of its wire, of the level's digits and of the pull-ups' switch on that line, points.
const WIRE_NAME: f32 = 32.0;
const WIRE: f32 = 64.0;
const LEVEL: f32 = 40.0;
const PULLUPS_SWITCH: f32 = 84.0;

/// A use of the two SBU pins.
struct Use {
    name: &'static str,
    /// Which wires it has.
    about: &'static str,
    /// What takes the pins for it; `None` for one that this panel starts.
    starts: Option<&'static str>,
    picture: Traces,
    is_it: fn(SbuFunction) -> bool,
}

const USES: [Use; 5] = [
    Use {
        name: "SWD",
        about: "Debug and flash a chip: SWCLK and SWDIO.",
        starts: Some("A debugger takes the pins when it connects."),
        picture: &[
            &[
                (4.0, 9.0),
                (8.0, 9.0),
                (8.0, 3.0),
                (12.0, 3.0),
                (12.0, 9.0),
                (16.0, 9.0),
                (16.0, 3.0),
                (20.0, 3.0),
                (20.0, 9.0),
                (24.0, 9.0),
                (24.0, 3.0),
                (28.0, 3.0),
                (28.0, 9.0),
                (32.0, 9.0),
                (32.0, 3.0),
                (36.0, 3.0),
                (36.0, 9.0),
            ],
            &[
                (4.0, 18.0),
                (10.0, 18.0),
                (10.0, 13.0),
                (20.0, 13.0),
                (20.0, 18.0),
                (26.0, 18.0),
                (26.0, 13.0),
                (38.0, 13.0),
            ],
        ],
        is_it: |function| function == SbuFunction::Swd,
    },
    Use {
        name: "UART",
        about: "The plug’s serial port: TX and RX.",
        starts: Some("The plug’s serial port takes the pins when it is opened."),
        picture: &[
            &[
                (4.0, 3.0),
                (10.0, 3.0),
                (10.0, 9.0),
                (14.0, 9.0),
                (14.0, 3.0),
                (22.0, 3.0),
                (22.0, 9.0),
                (26.0, 9.0),
                (26.0, 3.0),
                (38.0, 3.0),
            ],
            &[
                (4.0, 13.0),
                (16.0, 13.0),
                (16.0, 18.0),
                (22.0, 18.0),
                (22.0, 13.0),
                (26.0, 13.0),
                (26.0, 18.0),
                (30.0, 18.0),
                (30.0, 13.0),
                (38.0, 13.0),
            ],
        ],
        is_it: |function| matches!(function, SbuFunction::Uart { .. }),
    },
    Use {
        name: "I2C",
        about: "The plug’s I2C bus: SCL and SDA.",
        starts: Some("The plug’s I2C bus takes the pins when it is switched on."),
        picture: &[
            &[
                (4.0, 3.0),
                (11.0, 3.0),
                (11.0, 9.0),
                (15.0, 9.0),
                (15.0, 3.0),
                (19.0, 3.0),
                (19.0, 9.0),
                (23.0, 9.0),
                (23.0, 3.0),
                (27.0, 3.0),
                (27.0, 9.0),
                (31.0, 9.0),
                (31.0, 3.0),
                (38.0, 3.0),
            ],
            &[
                (4.0, 13.0),
                (8.0, 13.0),
                (8.0, 18.0),
                (18.0, 18.0),
                (18.0, 13.0),
                (26.0, 13.0),
                (26.0, 18.0),
                (32.0, 18.0),
                (32.0, 13.0),
                (38.0, 13.0),
            ],
        ],
        is_it: |function| function == SbuFunction::I2c,
    },
    Use {
        name: "GPIO",
        about: "Two plain pins, read or driven one by one.",
        starts: Some("The GPIO panel takes the pins when it switches one on."),
        picture: &[
            &[(4.0, 9.0), (18.0, 9.0), (18.0, 3.0), (38.0, 3.0)],
            &[(4.0, 13.0), (26.0, 13.0), (26.0, 18.0), (38.0, 18.0)],
        ],
        is_it: |function| function == SbuFunction::Gpio,
    },
    Use {
        name: "USB",
        about: "Both pins on port 4 of the hub, as USB data.",
        starts: None,
        picture: &[
            &[
                (4.0, 3.0),
                (10.0, 3.0),
                (14.0, 9.0),
                (20.0, 9.0),
                (24.0, 3.0),
                (30.0, 3.0),
                (34.0, 9.0),
                (38.0, 9.0),
            ],
            &[
                (4.0, 9.0),
                (10.0, 9.0),
                (14.0, 3.0),
                (20.0, 3.0),
                (24.0, 9.0),
                (30.0, 9.0),
                (34.0, 3.0),
                (38.0, 3.0),
            ],
        ],
        is_it: |function| function == SbuFunction::Usb,
    },
];

/// What the SBU pins do, who holds them, and their pull-ups.
pub(super) fn lines(ui: &mut Ui, device: &DevicePanel<Pins>, asks: &mut Vec<Ask>) {
    let pins = device.model();
    let held = pins.sbu_holder().map(|holder| words::held(&holder));
    let fact = match (&held, pins.sbu) {
        (Some(held), _) => held.as_str(),
        (None, Some(_)) => "free",
        (None, None) => "",
    };
    let nothing = held.is_none().then(|| sbu_said(pins, device.missing("sbu.function"), "Nothing holds the pins."));
    let release =
        PanelButton::new("Let go", "Ends what holds the SBU pins. They turn high impedance.").state(device.held(RELEASE, nothing));
    let (release, (usb, pullups)) = Section::new(sign::CHIP, "SBU pins").fact(fact).show_with(
        ui,
        |ui| ui.add(release),
        |ui| (tiles(ui, device, held.as_deref()), wires(ui, device)),
    );
    asks.extend(release.clicked().then_some(Ask::Release));
    asks.extend(usb);
    asks.extend(pullups);
}

/// A tile for each use; the one that has the pins is picked.
fn tiles(ui: &mut Ui, device: &DevicePanel<Pins>, held: Option<&str>) -> Option<Ask> {
    let now = device.model().sbu;
    let mut wants_usb = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = TILE_GAP;
        for of in &USES {
            let is_picked = now.is_some_and(of.is_it);
            let state = if is_picked { device.state() } else { tile_state(device, of, held) };
            let tile = Tile::new(of.name, of.about, Kind::Sideband, of.picture).picked(is_picked).link("sbu").state(state);
            wants_usb |= ui.add(tile).clicked() && !is_picked && of.starts.is_none();
        }
    });
    wants_usb.then_some(Ask::RouteUsb)
}

/// The state of the tile of a use that does not have the pins.
fn tile_state(device: &DevicePanel<Pins>, of: &Use, held: Option<&str>) -> State {
    let held = held.map(|held| format!("{held}. Let go first."));
    match of.starts {
        None if device.model().lacks_sbu_usb() => held_back(device.state(), Some(NO_SBU_USB.to_owned())),
        Some(starts) => held_back(device.state(), held.or_else(|| Some(starts.to_owned()))),
        None => device.held(ROUTE_USB, held),
    }
}

/// The wire on each SBU pin, their level and their pull-ups, on one line.
fn wires(ui: &mut Ui, device: &DevicePanel<Pins>) -> Option<Ask> {
    let pins = device.model();
    // a holder this app does not know has the pins too, they are not free then
    let unnamed = pins.sbu_holder().map(|_| "in use");
    let wires = pins.wires().map_or([unnamed; 2], |wires| wires.map(Some));
    ui.spacing_mut().interact_size.y = WIRE_ROW;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = WIRE_GAP;
        for (name, wire) in ["SBU1", "SBU2"].into_iter().zip(wires) {
            let about = "The wire on this pin of the plug.";
            let pin = Pin::new(name, about).width(WIRE).link("sbu").state(device.state());
            let pin = match wire {
                Some(wire) => pin.carries(Kind::Sideband, wire),
                None => pin,
            };
            row_with(ui, name, WIRE_NAME, |ui| ui.add(pin));
        }
        let about = "The high level of the SBU pins now: VIO, or 0 V while it is off.";
        let level = Number::volts(pins.sbu_level.as_ref().map(|level| level.to_f64()));
        ui.add(Value::new("SBU level", about, level).digits_width(LEVEL).link("vio").state(device.state()));
        pullups(ui, device)
    })
    .inner
}

fn pullups(ui: &mut Ui, device: &DevicePanel<Pins>) -> Option<Ask> {
    let about = "2.2 kΩ from both SBU pins to VIO, for I2C and open-drain pins. They need VIO.";
    let hold = device.missing(PULLUPS).map(str::to_owned);
    let switch = WordSwitch::new("Pull-ups", about, device.model().pullups)
        .words("pull-up", "no pull")
        .width(PULLUPS_SWITCH);
    switch.state(device.held(PULLUPS, hold)).show(ui).wanted.map(Ask::Pullups)
}

/// Who has H1 and H2 of the header.
pub(super) fn header(ui: &mut Ui, device: &DevicePanel<Pins>, asks: &mut Vec<Ask>) {
    let pins = device.model();
    let hold = match pins.header {
        Some(HeaderFunction::Uart) => Some("The header UART has H1 and H2 already.".to_owned()),
        _ => device.missing("header.io_function").map(str::to_owned),
    };
    let about = "Ends I2C or GPIO on H1 and H2. The header UART has them again.";
    let give_back = PanelButton::new("Give back", about).state(device.held(RELEASE_IO, hold));
    let (give_back, ()) = Section::new(sign::PINS, "Header").show_with(
        ui,
        |ui| ui.add(give_back),
        |ui| {
            row(ui, "H1 and H2", |ui| {
                let about = "Who has these two pins. The header UART has them from the start, until I2C or GPIO takes them.";
                let holder = pins.header_holder().map(|holder| words::held(&holder));
                ui.add(Value::new("H1 and H2", about, Number::text(holder, "")).quiet().state(device.state()));
            });
        },
    );
    asks.extend(give_back.clicked().then_some(Ask::ReleaseIo));
}

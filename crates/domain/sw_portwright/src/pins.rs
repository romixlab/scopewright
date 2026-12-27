//! Who drives the pins: the plug's data and SBU lines, the header, the level of the I/O (PWR-3).

use portwright_api::{
    BoardVariant, Cause, CcState, DataPath, HeaderFunction, Holder, Orientation, PdState, SbuFunction, TargetLevel, TargetState, VbusState,
    VioRange,
};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::{Millis, Volt};

/// The shortest time between two values of one property.
const CHANGES_MIN: Millis<u32> = Millis::new(50);

/// What the pins last said.
#[derive(Debug, Clone, Default)]
pub struct Pins {
    /// Which board it is: only one of them has the SBU lines on the hub.
    pub variant: Option<BoardVariant>,
    /// Whether the plug has power.
    pub vbus: Option<VbusState>,
    /// Whether the USB data lines reach the plug.
    pub data: Option<DataPath>,
    /// Which SBU line is the first wire.
    pub orientation: Option<Orientation>,
    /// What is on the plug's CC line. It has one, so this does not tell which way round the plug sits.
    pub cc: Option<CcState>,
    /// Where the PD source of the plug stands.
    pub pd: Option<PdState>,
    /// Whether the header's VBUS pin has power.
    pub header_vbus: Option<VbusState>,
    /// Whether the relay contact is closed.
    pub relay: Option<bool>,
    /// Who has H1 and H2 of the header.
    pub header: Option<HeaderFunction>,
    /// Who has the SBU lines.
    pub sbu: Option<SbuFunction>,
    /// The signal level the SBU lines have now; 0 while it is off.
    pub sbu_level: Option<Volt>,
    /// Whether both SBU lines are pulled up to VIO.
    pub pullups: Option<bool>,
    /// The signal level VIO is set to; 0 while it is off.
    pub vio: Option<Volt>,
    /// The levels VIO takes on this board.
    pub vio_range: Option<VioRange>,
    /// The last measurement of the target's level.
    pub target: Option<TargetLevel>,
}

/// What the picture of the board needs: the properties `plug` of the plug and `sbu` of the SBU pins, the PD state, the
/// header and the variant.
pub(crate) fn picture_plan(plug: &[&str], sbu: &[&str]) -> Plan {
    Plan::new()
        .follow("plug", plug, CHANGES_MIN)
        .follow("plug.pd", &["state"], CHANGES_MIN)
        .follow("header", &["vbus_sw", "relay", "io_function"], CHANGES_MIN)
        .follow("sbu", sbu, CHANGES_MIN)
        .read("device.variant")
}

impl Model for Pins {
    // the pull-ups cannot be followed, and a function that takes the lines may switch them off
    const READ_EVERY: Option<Millis<u32>> = Some(Millis::new(2_000));

    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(picture_plan(&["vbus", "data", "orientation", "cc"], &["function", "level"])
            .follow("vio", &["level", "target"], CHANGES_MIN)
            .read("sbu.pullups")
            .read("vio.range"))
    }

    // spirit-level: allow(function-complexity) one line per property, a split would scatter them
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "device.variant" => self.variant = Some(value.read()?),
            "plug.vbus" => self.vbus = Some(value.read()?),
            "plug.data" => self.data = Some(value.read()?),
            "plug.orientation" => self.orientation = Some(value.read()?),
            "plug.cc" => self.cc = Some(value.read()?),
            "plug.pd.state" => self.pd = Some(value.read()?),
            "header.vbus_sw" => self.header_vbus = Some(value.read()?),
            "header.relay" => self.relay = Some(value.read()?),
            "header.io_function" => self.header = Some(value.read()?),
            "sbu.function" => self.sbu = Some(value.read()?),
            "sbu.level" => self.sbu_level = Some(value.read()?),
            "sbu.pullups" => self.pullups = Some(value.read()?),
            "vio.level" => self.vio = Some(value.read()?),
            "vio.range" => self.vio_range = Some(value.read()?),
            "vio.target" => self.target = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Pins {
    /// Who holds the SBU lines, for [held](crate::words::held); `None` while they are free or not read.
    pub fn sbu_holder(&self) -> Option<Cause> {
        let holder = match self.sbu? {
            SbuFunction::Off => return None,
            SbuFunction::Swd => Holder::Swd,
            SbuFunction::Uart { .. } => Holder::SbuUart,
            SbuFunction::I2c => Holder::SbuI2c,
            SbuFunction::Gpio => Holder::PlugSbu,
            SbuFunction::Usb => Holder::SbuUsb,
            SbuFunction::Can => return Some(Cause::PlugCan),
            // the number only says that this app does not know the holder
            SbuFunction::Unknown(_) => return Some(Cause::Unknown(0)),
        };
        Some(Cause::Holder(holder))
    }

    /// Who holds H1 and H2 of the header, for [held](crate::words::held); `None` while it is not read.
    pub fn header_holder(&self) -> Option<Cause> {
        Some(match self.header? {
            HeaderFunction::Uart => Cause::Holder(Holder::HeaderUart),
            HeaderFunction::I2c => Cause::Holder(Holder::HeaderI2c),
            HeaderFunction::Gpio => Cause::Holder(Holder::HeaderGpioH1H2),
            HeaderFunction::Swd => Cause::HeaderSwd,
            HeaderFunction::Unknown(_) => Cause::Unknown(0),
        })
    }

    /// Whether the board has no port of its hub wired to the SBU lines; `false` until it said which board it is.
    pub fn lacks_sbu_usb(&self) -> bool {
        self.variant == Some(BoardVariant::Main)
    }

    /// Whether the plug's row B counts as its first side.
    pub fn is_turned(&self) -> bool {
        self.orientation == Some(Orientation::Swapped)
    }

    /// The wires on SBU1 and SBU2; `None` while nothing with named wires has the lines.
    pub fn wires(&self) -> Option<[&'static str; 2]> {
        let [first, second] = match self.sbu? {
            // the SWD session finds the side itself, and this level does not say which one it found
            SbuFunction::Swd if self.orientation == Some(Orientation::Auto) => ["SWD", "SWD"],
            SbuFunction::Swd => ["SWCLK", "SWDIO"],
            SbuFunction::Uart { .. } => ["TX", "RX"],
            SbuFunction::I2c => ["SCL", "SDA"],
            SbuFunction::Gpio => ["GPIO", "GPIO"],
            SbuFunction::Usb => ["USB", "USB"],
            // CAN stays on these lines whichever way the plug is in
            SbuFunction::Can => return Some(["RX", "TX"]),
            SbuFunction::Off | SbuFunction::Unknown(_) => return None,
        };
        Some(if self.is_turned() { [second, first] } else { [first, second] })
    }
}

/// What the measurement `target` found, as a sentence.
pub fn found(target: &TargetLevel) -> String {
    let volts = |level: &Volt| format!("{:.2} V", level.to_f64());
    let lines = || format!("SBU1 is at {}, SBU2 at {}", volts(&target.sbu1), volts(&target.sbu2));
    let level = || target.level.as_ref().map_or_else(|| "a level".to_owned(), volts);
    match target.state {
        TargetState::NotMeasured => "Not measured yet.".to_owned(),
        TargetState::Found => format!("The target is at {}.", level()),
        TargetState::Silent => "No level found: the target has no power or is silent.".to_owned(),
        TargetState::Changing => "No level found: the lines did not get steady.".to_owned(),
        TargetState::Unusual => format!("No usual level: {}.", lines()),
        TargetState::Differ => format!("Two different levels: {}.", lines()),
        TargetState::BelowVio => format!("The target is at {}, below VIO: the plug UART does not drive.", level()),
        _ => "The dongle's firmware is newer than this app: the result is not known here.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::held;

    /// The pins after `function` took the SBU lines.
    fn with(function: SbuFunction, orientation: Orientation) -> Pins {
        let mut pins = Pins::default();
        pins.take(&Value::of("sbu.function", None, &function).expect("a function")).expect("it is taken");
        pins.take(&Value::of("plug.orientation", None, &orientation).expect("a side")).expect("it is taken");
        pins
    }

    #[test]
    fn the_holder_of_the_sbu_lines_has_a_name() {
        assert_eq!(Pins::default().sbu_holder(), None);
        assert_eq!(with(SbuFunction::Off, Orientation::Auto).sbu_holder(), None);
        let holder = with(SbuFunction::Swd, Orientation::Auto).sbu_holder().expect("a holder");
        assert_eq!(held(&holder), "In use by an SWD session");
        let holder = with(SbuFunction::Can, Orientation::Auto).sbu_holder().expect("a holder");
        assert_eq!(held(&holder), "In use by the plug CAN (can[0])");
    }

    #[test]
    fn a_turned_plug_swaps_the_wires() {
        assert_eq!(with(SbuFunction::I2c, Orientation::Normal).wires(), Some(["SCL", "SDA"]));
        assert_eq!(with(SbuFunction::I2c, Orientation::Swapped).wires(), Some(["SDA", "SCL"]));
        assert_eq!(with(SbuFunction::Can, Orientation::Swapped).wires(), Some(["RX", "TX"]), "CAN does not turn");
        assert_eq!(with(SbuFunction::Off, Orientation::Swapped).wires(), None);
    }

    #[test]
    fn an_swd_session_that_finds_the_side_itself_names_no_wire() {
        assert_eq!(with(SbuFunction::Swd, Orientation::Auto).wires(), Some(["SWD", "SWD"]));
        assert_eq!(with(SbuFunction::Swd, Orientation::Normal).wires(), Some(["SWCLK", "SWDIO"]));
    }

    #[test]
    fn a_measurement_says_what_it_found() {
        let target = |state, level| TargetLevel { state, level, sbu1: Volt::milli(1_800), sbu2: Volt::milli(0) };
        assert_eq!(found(&target(TargetState::Found, Some(Volt::milli(1_800)))), "The target is at 1.80 V.");
        assert_eq!(found(&target(TargetState::Unusual, None)), "No usual level: SBU1 is at 1.80 V, SBU2 at 0.00 V.");
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of("vio.range", None, &7_u8).expect("a byte");
        assert!(Pins::default().take(&wrong).is_err());
    }
}

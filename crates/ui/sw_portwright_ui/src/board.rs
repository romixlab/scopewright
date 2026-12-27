//! The Portwright board as the panels draw it, made of the picture that `sw_portwright` holds, and what each contact
//! carries now. The part names are the board's: `J501` the plug, `J401` the receptacle to the computer, `J701` the header.

use std::sync::LazyLock;
use sw_pcb::Part;
use sw_pcb_ui::Drawn;
use sw_portwright::board::{NAMES, SNAPSHOT, lit};
use sw_portwright::pins::Pins;
use ve_device::BandTone;

/// The plug to the device, and the header, on the board.
pub const PLUG: &str = "J501";
pub const HEADER: &str = "J701";

/// The board, or why its drawing cannot be read.
pub static BOARD: LazyLock<Result<Drawn, String>> = LazyLock::new(|| {
    let picture = sw_pcb::read(SNAPSHOT, Some(NAMES)).map_err(|why| why.to_string())?;
    Drawn::new(picture).map_err(|why| why.to_string())
});

/// The part `reference` with the names of its pins.
pub fn part(reference: &str) -> Option<&'static Part> {
    BOARD.as_ref().ok()?.picture().part(reference)
}

/// What the contact `contact` of `part` carries now.
pub fn contact_tone(pins: &Pins, part: &str, contact: &str) -> BandTone {
    let board = BOARD.as_ref().ok();
    board.map_or(BandTone::Off, |board| board.tone(part, contact, |property| lit(pins, property)))
}

/// What the plug's contact `contact` carries: `A5` is CC.
pub fn plug_tone(pins: &Pins, contact: &str) -> BandTone {
    contact_tone(pins, PLUG, contact)
}

/// The SBU lines: lit while something holds them.
pub fn sbu_tone(pins: &Pins) -> BandTone {
    plug_tone(pins, "A8")
}

/// H1 and H2 of the header: lit while something holds them.
pub fn header_io_tone(pins: &Pins) -> BandTone {
    contact_tone(pins, HEADER, "2")
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{DataPath, HeaderFunction, SbuFunction, VbusState};
    use ve_device::Kind;

    #[test]
    fn a_contact_is_lit_by_what_it_carries() {
        let mut pins = Pins::default();
        assert!(matches!(contact_tone(&pins, "J501", "A8"), BandTone::Off));
        assert!(matches!(contact_tone(&pins, "J701", "2"), BandTone::Off));
        pins.sbu = Some(SbuFunction::Swd);
        pins.header = Some(HeaderFunction::Uart);
        pins.vbus = Some(VbusState::Fault);
        pins.relay = Some(true);
        assert!(matches!(contact_tone(&pins, "J501", "A8"), BandTone::Kind(Kind::Sideband)));
        assert!(matches!(contact_tone(&pins, "J701", "2"), BandTone::Kind(Kind::Header)));
        assert!(matches!(contact_tone(&pins, "J501", "B4"), BandTone::Trouble));
        assert!(matches!(contact_tone(&pins, "J701", "11"), BandTone::On));
    }

    #[test]
    fn the_receptacle_is_live_whenever_the_dongle_answers() {
        let pins = Pins::default();
        assert!(matches!(contact_tone(&pins, "J401", "B9"), BandTone::On));
        assert!(matches!(contact_tone(&pins, "J401", "B7"), BandTone::Kind(Kind::Data)));
        assert!(matches!(contact_tone(&pins, "J401", "A5"), BandTone::Off));
    }

    #[test]
    fn a_test_pad_of_the_plug_carries_no_data() {
        let pins = Pins { data: Some(DataPath::Connected), ..Pins::default() };
        assert!(matches!(plug_tone(&pins, "A6"), BandTone::Kind(Kind::Data)));
        assert!(matches!(plug_tone(&pins, "B6"), BandTone::Off));
    }

    #[test]
    fn the_drawing_is_read() {
        assert_eq!(BOARD.as_ref().err(), None);
    }
}

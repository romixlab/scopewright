//! The Portwright board (B153 rev B) as the Pins panel draws it, in millimetres: `assets/board.json`, from the board's
//! KiCad file. The part names are the board's: `J501` the plug, `J401` the receptacle to the computer, `J701` the header.

use portwright_api::{DataPath, PdState, VbusState};
use serde::Deserialize;
use std::sync::LazyLock;
use sw_portwright::pins::Pins;
use ve_device::{BandTone, Board, BoardPart, Kind, PathError};

/// The header's name, its first pin, the distance between two and how many it has.
const HEADER: (&str, [f32; 2], f32, u8) = ("J701", [24.34, 1.8], 2.54, 12);

/// The drawing as its file holds it.
#[derive(Deserialize)]
struct Drawing {
    outline: String,
    /// Each hole's middle and its diameter.
    holes: Vec<[f32; 3]>,
    /// The places of the small parts: left, top, width, height.
    small: Vec<[f32; 4]>,
    parts: Vec<Part>,
}

/// A part that is told from the others.
#[derive(Deserialize)]
struct Part {
    name: String,
    plug: bool,
    body: [f32; 4],
    lines: String,
    /// The contacts by the names of their pins.
    contacts: Vec<(String, [f32; 4])>,
}

impl Part {
    fn drawn(self) -> Result<BoardPart, PathError> {
        let part = match (self.name == HEADER.0, self.plug) {
            (true, _) => return Ok(BoardPart::header(HEADER.0, HEADER.1, HEADER.2, HEADER.3)),
            (false, true) => BoardPart::plug(&self.name, self.body),
            (false, false) => BoardPart::chip(&self.name, self.body),
        };
        let part = part.lines(&self.lines)?;
        Ok(self.contacts.iter().fold(part, |part, (name, place)| part.contact(name, *place)))
    }
}

/// The board, or why its drawing cannot be read.
pub static BOARD: LazyLock<Result<Board, String>> = LazyLock::new(|| {
    let drawing = serde_json::from_str(include_str!("../assets/board.json")).map_err(|why| why.to_string())?;
    drawn(drawing).map_err(|why| why.to_string())
});

fn drawn(drawing: Drawing) -> Result<Board, PathError> {
    let mut board = Board::new(&drawing.outline)?.small_parts(drawing.small);
    for [x, y, diameter] in drawing.holes {
        board = board.hole([x, y], diameter);
    }
    for part in drawing.parts {
        board = board.part(part.drawn()?);
    }
    Ok(board)
}

/// What the contact `contact` of `part` carries now.
pub fn contact_tone(pins: &Pins, part: &str, contact: &str) -> BandTone {
    match part {
        "J401" => receptacle_tone(contact),
        "J501" => plug_tone(pins, contact),
        "J701" => header_tone(pins, contact),
        _ => BandTone::Off,
    }
}

/// What the plug's contact `contact` carries: `A5` is CC.
pub fn plug_tone(pins: &Pins, contact: &str) -> BandTone {
    match contact {
        "A4" | "A9" | "B4" | "B9" => switch_tone(pins.vbus),
        "A5" => lit(matches!(pins.pd, Some(PdState::Contract { .. })), Kind::Contract),
        "A6" | "A7" => lit(pins.data == Some(DataPath::Connected), Kind::Data),
        "A8" | "B8" => sbu_tone(pins),
        _ => BandTone::Off,
    }
}

/// The SBU lines: lit while something holds them.
pub fn sbu_tone(pins: &Pins) -> BandTone {
    lit(pins.sbu_holder().is_some(), Kind::Sideband)
}

/// H1 and H2 of the header: lit while something holds them.
pub fn header_io_tone(pins: &Pins) -> BandTone {
    lit(pins.header_holder().is_some(), Kind::Header)
}

/// The receptacle powers the dongle and carries its USB, so both are there whenever the dongle answers.
fn receptacle_tone(contact: &str) -> BandTone {
    match contact {
        "A4" | "A9" | "B4" | "B9" => BandTone::On,
        "A6" | "A7" | "B6" | "B7" => BandTone::Kind(Kind::Data),
        _ => BandTone::Off,
    }
}

fn header_tone(pins: &Pins, contact: &str) -> BandTone {
    match contact {
        "2" | "3" => header_io_tone(pins),
        "10" => switch_tone(pins.header_vbus),
        "11" | "12" if pins.relay == Some(true) => BandTone::On,
        _ => BandTone::Off,
    }
}

fn switch_tone(switch: Option<VbusState>) -> BandTone {
    match switch {
        Some(VbusState::On) => BandTone::On,
        Some(VbusState::Fault | VbusState::Tripped(_)) => BandTone::Trouble,
        _ => BandTone::Off,
    }
}

fn lit(is_lit: bool, kind: Kind) -> BandTone {
    if is_lit { BandTone::Kind(kind) } else { BandTone::Off }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{HeaderFunction, SbuFunction};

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

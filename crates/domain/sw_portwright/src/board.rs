//! The board of the dongle, B153 rev B, as a picture (DEV-39), and which of its pins are live.
//!
//! `assets/b153b.board.toml` is the snapshot of its `KiCad` file, `assets/b153b.picture.toml` names its parts and nets. The
//! part names are the board's: `J501` the plug, `J401` the receptacle to the computer, `J701` the header.

use crate::pins::Pins;
use portwright_api::{DataPath, PdState, VbusState};
use sw_pcb::Lit;

/// What the library calls it.
pub const ID: &str = "b153b";
/// The snapshot of its `KiCad` file.
pub const SNAPSHOT: &str = include_str!("../assets/b153b.board.toml");
/// The names of its parts, pins and nets.
pub const NAMES: &str = include_str!("../assets/b153b.picture.toml");

/// How the property at the path `property` stands, as the pins show it. One that this app does not know is off.
pub fn lit(pins: &Pins, property: &str) -> Lit {
    match property {
        "plug.vbus" => switch(pins.vbus),
        "plug.data" => on(pins.data == Some(DataPath::Connected)),
        "plug.pd.state" => on(matches!(pins.pd, Some(PdState::Contract { .. }))),
        "sbu.function" => on(pins.sbu_holder().is_some()),
        "header.io_function" => on(pins.header_holder().is_some()),
        "header.vbus_sw" => switch(pins.header_vbus),
        "header.relay" => on(pins.relay == Some(true)),
        _ => Lit::Off,
    }
}

fn switch(switch: Option<VbusState>) -> Lit {
    match switch {
        Some(VbusState::On) => Lit::On,
        Some(VbusState::Fault | VbusState::Tripped(_)) => Lit::Fault,
        _ => Lit::Off,
    }
}

fn on(is_on: bool) -> Lit {
    if is_on { Lit::On } else { Lit::Off }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{HeaderFunction, SbuFunction};
    use sw_pcb::{Kind, Live, Picture, read};

    /// The properties [lit] knows.
    const KNOWN: [&str; 7] = [
        "plug.vbus",
        "plug.data",
        "plug.pd.state",
        "sbu.function",
        "header.io_function",
        "header.vbus_sw",
        "header.relay",
    ];

    fn picture() -> Picture {
        read(SNAPSHOT, Some(NAMES)).unwrap_or_else(|why| panic!("{why}"))
    }

    #[test]
    fn the_board_lies_with_its_plug_to_the_left() {
        let board = picture();
        let right = board.outline.iter().map(|p| p.x).fold(0.0, f32::max);
        let lower = board.outline.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!((right - 54.1).abs() < 0.01, "{right} mm wide");
        assert!((lower - 37.3).abs() < 0.01, "{lower} mm high");
        let plug = board.part("J501").expect("the plug");
        assert!((plug.body.min.x + 7.05).abs() < 0.01, "{:?}", plug.body);
        assert_eq!((plug.kind, plug.outline.len()), (Kind::Plug, 22));
        assert!(!plug.lines.is_empty(), "no line work");
        let header = board
            .part("J701")
            .and_then(|part| part.pin("1"))
            .expect("the first pin")
            .pads
            .first()
            .expect("a pad")
            .middle();
        assert!((header.x - 24.34).abs() < 0.01 && (header.y - 1.8).abs() < 0.01, "{header:?}");
    }

    #[test]
    fn a_chip_has_its_pads_and_its_line_work() {
        let board = picture();
        assert_eq!(board.parts.len(), 16);
        for part in &board.parts {
            assert!(!part.lines.is_empty(), "{} has no line work", part.reference);
            assert!(!part.pins.is_empty(), "{} has no pads", part.reference);
        }
        let chip = board.part("U201").expect("the microcontroller");
        let pads: usize = chip.pins.iter().map(|pin| pin.pads.len()).sum();
        assert_eq!((chip.pins.len(), pads), (48, 157), "pads of one number are one pin");
    }

    #[test]
    fn a_mounting_hole_has_no_box() {
        let board = picture();
        assert_eq!(board.holes.len(), 5);
        for hole in &board.holes {
            let is_box = |area: &&sw_pcb::Area| {
                let middle = area.middle();
                (middle.x - hole.at.x).hypot(middle.y - hole.at.y) < 0.1
            };
            assert_eq!(board.small.iter().find(is_box), None, "a box over the hole at {:?}", hole.at);
        }
    }

    #[test]
    fn every_property_of_the_board_is_known() {
        let board = picture();
        let pins = board.parts.iter().flat_map(|part| &part.pins);
        for pin in pins {
            if let Some(Live::With(property)) = &pin.live {
                assert!(KNOWN.contains(&property.as_str()), "{property} is not known");
            }
        }
    }

    #[test]
    fn a_pin_is_lit_by_its_property() {
        let pins = Pins {
            vbus: Some(VbusState::On),
            data: Some(DataPath::Connected),
            sbu: Some(SbuFunction::Swd),
            header: Some(HeaderFunction::Uart),
            header_vbus: Some(VbusState::Fault),
            relay: Some(true),
            ..Pins::default()
        };
        let lit = KNOWN.map(|property| lit(&pins, property));
        assert_eq!(lit, [Lit::On, Lit::On, Lit::Off, Lit::On, Lit::On, Lit::Fault, Lit::On]);
        assert!(KNOWN.iter().all(|property| super::lit(&Pins::default(), property) == Lit::Off), "unread is off");
    }
}

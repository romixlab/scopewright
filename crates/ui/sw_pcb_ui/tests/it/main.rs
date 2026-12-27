//! A made-up board, drawn from its two files.

use sw_pcb::{Lit, read};
use sw_pcb_ui::Drawn;
use ve_device::{BandTone, Kind};

/// The board of `sw_pcb`'s own tests: 40 by 20 mm, with a header and a plug that reaches 3 mm past the left edge.
const BOARD: &str = include_str!("../../../../foundation/sw_pcb/tests/it/relay.board.toml");
const NAMES: &str = include_str!("../../../../foundation/sw_pcb/tests/it/relay.picture.toml");

fn relay(names: &str) -> Drawn {
    Drawn::new(read(BOARD, Some(names)).expect("the made-up board")).expect("a drawing")
}

#[test]
fn a_part_lies_where_its_outline_is() {
    let drawn = relay(NAMES);
    let bounds = drawn.board().bounds();
    assert!((bounds.left() + 3.0).abs() < 0.01, "the plug reaches past the edge: {bounds:?}");
    assert!((bounds.width() - 43.0).abs() < 0.01, "{bounds:?}");
    let header = drawn.board().body("J1").expect("the header");
    assert!((header.center().x - 11.5).abs() < 0.01, "{header:?}");
    assert_eq!(drawn.board().body("R1"), None, "a small part has no name");
}

#[test]
fn a_pin_has_the_colour_of_what_it_carries() {
    let drawn = relay(NAMES);
    let tone = |part, number, lit| drawn.tone(part, number, |property| if property == "relay.0" { lit } else { Lit::Off });
    assert_eq!(tone("J1", "1", Lit::Off), BandTone::Off);
    assert_eq!(tone("J1", "1", Lit::On), BandTone::On);
    assert_eq!(tone("J1", "1", Lit::Fault), BandTone::Trouble);
    assert_eq!(tone("J2", "A4", Lit::Off), BandTone::On, "always there");
    assert_eq!(tone("J2", "A1", Lit::On), BandTone::Off, "ground has no colour");
    assert_eq!(tone("J2", "none", Lit::On), BandTone::Off);
}

#[test]
fn each_kind_of_signal_has_its_colour() {
    let kinds = [
        ("data", Kind::Data),
        ("contract", Kind::Contract),
        ("sideband", Kind::Sideband),
        ("signal", Kind::Header),
    ];
    for (carries, kind) in kinds {
        let drawn = relay(&NAMES.replace("carries = \"power\"", &format!("carries = \"{carries}\"")));
        assert_eq!(drawn.tone("J1", "1", |_| Lit::On), BandTone::Kind(kind));
    }
}

#[test]
fn an_outline_that_crosses_itself_leaves_the_box() {
    let start = BOARD.find("outline = [[-3.0").expect("the plug's outline");
    let end = BOARD[start..].find('\n').expect("the end of its line") + start;
    let crossed = format!("{}outline = [[-3.0, -3.0], [3.0, 3.0], [3.0, -3.0], [-3.0, 3.0]]{}", &BOARD[..start], &BOARD[end..]);
    let drawn = Drawn::new(read(&crossed, Some(NAMES)).expect("a board")).expect("a drawing");
    let plug = drawn.board().body("J2").expect("the plug");
    assert!((plug.width() - 6.0).abs() < 0.01, "{plug:?}");
}

//! What a pin is called and carries: from its own entry, its net, or the board.

use crate::{BOARD, relay};
use sw_pcb::{Carries, Lit, Live, read};

#[test]
fn a_pin_is_named_by_its_net() {
    let board = relay();
    let pin = board.part("J1").and_then(|part| part.pin("1")).expect("a pin");
    assert_eq!((pin.name.as_str(), pin.about.as_str()), ("R1", "One end of the relay contact."));
    assert_eq!(pin.net.as_deref(), Some("/Drive/RL1_EXT"));
    assert_eq!(pin.carries, Carries::Power);
    assert_eq!(pin.live, Some(Live::With("relay.0".to_owned())));
    // the same net on another part
    let chip = board.part("U1").and_then(|part| part.pin("1")).expect("a pin");
    assert_eq!(chip.name, "R1");
}

#[test]
fn an_own_entry_goes_before_the_net_key_by_key() {
    let board = relay();
    let pin = board.part("U1").and_then(|part| part.pin("2")).expect("a pin");
    assert_eq!(pin.name, "supply");
    assert_eq!(pin.about, "The supply.", "what the entry does not say comes from the net");
    assert_eq!(pin.live, Some(Live::Always));
    let key = board.part("J1").and_then(|part| part.pin("4")).expect("a pin");
    assert_eq!((key.name.as_str(), key.carries, &key.net), ("key", Carries::Nothing, &None));
}

#[test]
fn a_net_without_an_entry_gives_the_last_part_of_its_name() {
    let board = relay();
    let pin = board.part("J1").and_then(|part| part.pin("2")).expect("a pin");
    assert_eq!((pin.name.as_str(), pin.carries, &pin.live), ("RL2_EXT", Carries::Signal, &None));
}

#[test]
fn a_pin_without_a_net_has_its_number() {
    let board = read(BOARD, None).expect("a board");
    let pin = board.part("J1").and_then(|part| part.pin("4")).expect("a pin");
    assert_eq!(pin.name, "4");
}

#[test]
fn a_pin_is_lit_by_its_property() {
    let board = relay();
    let lit = |part: &str, number: &str| {
        let pin = board.part(part).and_then(|part| part.pin(number)).expect("a pin");
        pin.lit(|property| if property == "relay.0" { Lit::Fault } else { Lit::Off })
    };
    assert_eq!(lit("J1", "1"), Lit::Fault);
    assert_eq!(lit("J2", "A4"), Lit::On, "always");
    assert_eq!(lit("J1", "2"), Lit::Off, "nothing tells it");
}

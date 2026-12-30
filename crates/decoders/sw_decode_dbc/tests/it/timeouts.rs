//! Signals whose message stays away.

use crate::{FILE, feed, kind_of, unknowns};
use sw_decode_api::{Decoded, Decoder, Input, Span};
use sw_decode_dbc::FRAMES;
use ww_api::prelude::{MaxLen, RefVec, SerializeShrinkWrap as _, U4};
use ww_can_bus::{CanId, Frame, FrameKind, RxFrame};
use ww_si::Nanos;

/// The cycle of the engine in the file.
const CYCLE: i64 = 100_000_000;
/// The engine's frame: a speed of 1 rpm.
const ENGINE: (u32, &[u8]) = (0x100, &[4, 0, 0, 0, 0, 0, 0, 0]);
/// A frame the file does not know.
const OTHER: (u32, &[u8]) = (0x200, &[1]);
/// The lane of the engine's speed.
const SPEED: &str = "Engine.Speed";

/// A decoder of [FILE] with `lanes`, where the engine has a cycle of 100 ms and the gear has none.
fn decoder(lanes: &[&str]) -> Box<dyn Decoder> {
    let cycles: &[u8] = br#"
BA_DEF_ BO_ "GenMsgCycleTime" INT 0 10000;
BA_DEF_DEF_ "GenMsgCycleTime" 0;
BA_ "GenMsgCycleTime" BO_ 256 100;
"#;
    kind_of(&[FILE, cycles].concat(), lanes).make(&[]).expect("no parameters")
}

#[test]
fn a_signal_is_unknown_from_three_cycles_after_its_last_frame() {
    let mut decoder = decoder(&[SPEED]);
    let mut written = Vec::new();
    feed(&mut *decoder, ENGINE, 0, &mut written);
    feed(&mut *decoder, ENGINE, CYCLE, &mut written);
    // the last moment at which the engine is not late, and the first at which it is: another identifier tells the time
    feed(&mut *decoder, OTHER, 4 * CYCLE, &mut written);
    assert_eq!(unknowns(&written, SPEED), [(10, false)]);
    feed(&mut *decoder, OTHER, 4 * CYCLE + 1, &mut written);
    feed(&mut *decoder, OTHER, 9 * CYCLE, &mut written);
    let late = 4 * CYCLE + 10;
    assert_eq!(unknowns(&written, SPEED), [(10, false), (late, true)], "it is told once, at the time it ran out");
    feed(&mut *decoder, ENGINE, 10 * CYCLE, &mut written);
    assert_eq!(unknowns(&written, SPEED)[2..], [(10 * CYCLE + 10, false)], "the same value is told again");
}

#[test]
fn the_late_frame_itself_ends_the_wait() {
    let mut decoder = decoder(&[SPEED]);
    let mut written = Vec::new();
    feed(&mut *decoder, ENGINE, 0, &mut written);
    feed(&mut *decoder, ENGINE, 8 * CYCLE, &mut written);
    assert_eq!(unknowns(&written, SPEED), [(10, false), (3 * CYCLE + 10, true), (8 * CYCLE + 10, false)]);
}

#[test]
fn the_end_of_the_input_ends_the_wait() {
    let mut decoder = decoder(&[SPEED, "Gear.Ratio"]);
    let mut written = Vec::new();
    feed(&mut *decoder, ENGINE, 0, &mut written);
    feed(&mut *decoder, (0x18FF_01FE, &[0, 50, 0, 0]), 100, &mut written);
    decoder.finish(&mut written);
    assert_eq!(unknowns(&written, SPEED), [(10, false), (3 * CYCLE + 10, true)]);
    assert_eq!(unknowns(&written, "Gear.Ratio"), [(110, false)], "a message without a cycle is held");
}

#[test]
fn a_message_without_a_cycle_is_held() {
    let mut decoder = decoder(&["Gear.Ratio"]);
    let mut written = Vec::new();
    feed(&mut *decoder, (0x18FF_01FE, &[0, 50, 0, 0]), 0, &mut written);
    feed(&mut *decoder, OTHER, 1_000 * CYCLE, &mut written);
    assert_eq!(unknowns(&written, "Gear.Ratio"), [(10, false)]);
}

#[test]
fn a_signal_lost_already_is_not_told_late_too() {
    let mut decoder = decoder(&[SPEED]);
    let mut written = Vec::new();
    feed(&mut *decoder, ENGINE, 0, &mut written);
    decoder.gap(&FRAMES.name, None, &mut written);
    feed(&mut *decoder, OTHER, 9 * CYCLE, &mut written);
    decoder.finish(&mut written);
    assert_eq!(unknowns(&written, SPEED), [(10, false), (11, true)]);
}

#[test]
fn a_remote_frame_asks_for_the_message_and_does_not_keep_it_alive() {
    let mut decoder = decoder(&[SPEED]);
    let mut written: Vec<Decoded> = Vec::new();
    feed(&mut *decoder, ENGINE, 0, &mut written);
    for at in [2 * CYCLE, 4 * CYCLE] {
        let frame = Frame {
            id: CanId::standard(0x100).expect("11 bits"),
            kind: FrameKind::Remote { len: U4::new(8).expect("4 bits") },
            data: MaxLen::new_unchecked(RefVec::new_bytes(&[])),
        };
        let mut buffer = [0; 128];
        let item = RxFrame { frame, filter: None }.to_ww_bytes(&mut buffer).expect("a frame");
        decoder
            .feed(Input { port: &FRAMES.name, span: Span::at(Nanos::new(at)), item }, &mut written)
            .expect("a frame");
    }
    assert_eq!(unknowns(&written, SPEED), [(10, false), (3 * CYCLE + 10, true)]);
}

//! Signals with a lane of their own.

use crate::{feed, kind};
use sw_decode_api::{Decoded, Shape};
use sw_decode_dbc::FRAMES;
use sw_items::can::{SignalNumber, SignalQuantityOwned, SignalStateOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// What was written to `port`, with its times.
fn of<'a>(written: &'a [Decoded], port: &str) -> Vec<(i64, &'a [u8])> {
    let of_port = written.iter().filter(|decoded| decoded.port == port);
    of_port.map(|decoded| (decoded.span.start.get(), decoded.item.as_slice())).collect()
}

#[test]
fn a_lane_holds_its_value_until_it_changes() {
    let kind = kind(&["Engine.Speed", "Engine.Coolant", "Engine.State"]);
    let ports: Vec<_> = kind.about.outputs.iter().map(|port| (port.name.as_ref(), port.shape)).collect();
    let held = Shape::Held;
    assert_eq!(
        ports,
        [
            ("messages", Shape::Spans),
            ("Engine.Speed", held),
            ("Engine.Coolant (degC)", held),
            ("Engine.State", held)
        ]
    );
    let mut decoder = kind.make(&[]).expect("no parameters");
    let mut written = Vec::new();
    feed(&mut *decoder, (0x100, &[4, 0, 60, 0, 0, 0, 2, 0]), 0, &mut written);
    feed(&mut *decoder, (0x100, &[4, 0, 61, 0, 0, 0, 2, 0]), 100, &mut written);
    let speed = of(&written, "Engine.Speed");
    assert_eq!(speed.len(), 1, "the same value is not told again");
    let quantity = SignalQuantityOwned::from_ww_bytes_owned(speed[0].1).expect("a quantity");
    assert_eq!((speed[0].0, quantity.value.to_string().as_str()), (10, "1 rev/min"));
    let coolant = of(&written, "Engine.Coolant (degC)");
    let values: Vec<_> = coolant
        .iter()
        .map(|(at, item)| (*at, SignalNumber::from_ww_bytes_owned(item).expect("a number").value))
        .collect();
    assert_eq!(values, [(10, 20.0), (110, 21.0)]);
    let state = SignalStateOwned::from_ww_bytes_owned(of(&written, "Engine.State")[0].1).expect("a state");
    assert_eq!(state.label.as_ref().map(|label| label.as_str()), Some("Running"));
}

#[test]
fn lost_frames_leave_a_lane_unknown_until_the_next() {
    let mut decoder = kind(&["Engine.Speed"]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    decoder.gap(&FRAMES.name, None, &mut written);
    assert_eq!(written, [], "nothing was known before");
    feed(&mut *decoder, (0x100, &[4, 0, 0, 0, 0, 0, 0, 0]), 0, &mut written);
    decoder.gap(&FRAMES.name, None, &mut written);
    decoder.gap(&FRAMES.name, None, &mut written);
    feed(&mut *decoder, (0x100, &[4, 0, 0, 0, 0, 0, 0, 0]), 100, &mut written);
    let told: Vec<_> = of(&written, "Engine.Speed").iter().map(|(at, item)| (*at, item.is_empty())).collect();
    assert_eq!(told, [(10, false), (11, true), (110, false)]);
}

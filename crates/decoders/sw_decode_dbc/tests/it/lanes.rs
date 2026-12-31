//! Signals with a lane of their own.

use crate::{feed, kind, kind_of, messages, of, unknowns};
use sw_can_items::{RawNumber, SignalNumber, SignalQuantityOwned, SignalStateOwned};
use sw_decode_api::Shape;
use sw_decode_dbc::FRAMES;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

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
            ("Engine.Coolant (°C)", held),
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
    let coolant = of(&written, "Engine.Coolant (°C)");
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
    assert_eq!(unknowns(&written, "Engine.Speed"), [(10, false), (11, true), (110, false)]);
}

#[test]
fn a_lane_of_one_page_holds_while_other_pages_come() {
    let mut decoder = kind(&["Gear.Ratio"]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    // page 0 has the ratio, page 1 the oil, page 2 nothing
    for (at, page, low) in [(0, 0, 50), (100, 1, 7), (200, 2, 8), (300, 0, 50), (400, 0, 51)] {
        feed(&mut *decoder, (0x18FF_01FE, &[page, low, 0, 0]), at, &mut written);
    }
    decoder.finish(&mut written);
    assert_eq!(unknowns(&written, "Gear.Ratio"), [(10, false), (410, false)]);
}

#[test]
fn a_float_that_is_no_number_leaves_the_lane_unknown_and_stays_in_the_message() {
    const FLOATS: &[u8] = b"BO_ 512 Probe: 4 Ecu\n SG_ Level : 0|32@1- (1,0) [0|0] \"\" Dash\nSIG_VALTYPE_ 512 Level : 1;\n";
    let mut decoder = kind_of(FLOATS, &["Probe.Level"]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    for (at, level) in [(0, f32::NAN), (100, 1.5), (200, f32::NAN), (300, f32::NAN), (400, 1.5)] {
        feed(&mut *decoder, (0x200, &level.to_le_bytes()), at, &mut written);
    }
    assert_eq!(unknowns(&written, "Probe.Level"), [(110, false), (210, true), (410, false)]);
    let raws: Vec<_> = messages(&written).iter().map(|message| message.signals[0].raw).collect();
    assert_eq!(raws.len(), 5, "each frame is a message");
    assert!(matches!(raws[2], RawNumber::Float(number) if number.is_nan()), "{:?}", raws[2]);
    assert_eq!(raws[4], RawNumber::Float(1.5));
}

#[test]
fn a_pressure_in_bar_is_a_quantity_and_a_temperature_in_c_says_so() {
    const FILE: &[u8] =
        b"BO_ 13274 Oil: 2 Ecu\n SG_ OilTemp : 0|8@1+ (1,-40) [0|0] \"C\" Dash\n SG_ OilPressure : 8|8@1+ (0.5,0) [0|0] \"bar\" Dash\n";
    let kind = kind_of(FILE, &["Oil.OilTemp", "Oil.OilPressure"]);
    let ports: Vec<_> = kind.about.outputs.iter().map(|port| port.name.as_ref()).collect();
    assert_eq!(ports, ["messages", "Oil.OilTemp (°C)", "Oil.OilPressure"]);
    let mut decoder = kind.make(&[]).expect("no parameters");
    let mut written = Vec::new();
    // the file does not mark the identifier as one of 29 bits
    feed(&mut *decoder, (13_274, &[60, 5]), 0, &mut written);
    let pressure = SignalQuantityOwned::from_ww_bytes_owned(of(&written, "Oil.OilPressure")[0].1).expect("a quantity");
    assert_eq!(pressure.value.to_string(), "2.5 bar");
    let units: Vec<_> = messages(&written)[0].signals.iter().map(|signal| signal.unit.as_str().to_owned()).collect();
    assert_eq!(units, ["C", "bar"], "a message has them as the file writes them");
}

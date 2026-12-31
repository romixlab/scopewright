//! How far the live values are behind (REC-26), with the times the test gives.

use crate::bench::{CURRENT, EVERY, ROLE, current, feeder, live, ms};
use core::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use sw_capture::delay::Frame;
use sw_capture::{Tick, TickSpan};
use sw_live::OwnValue;
use ww_si::{Nanos, Watt};

#[test]
fn a_live_value_is_measured_from_its_arrival_to_the_lane_that_drew_it() {
    let now = Arc::new(AtomicI64::new(ms(1_002).0));
    let told = now.clone();
    let live = live().timed(Arc::new(move || Tick(told.load(Ordering::Relaxed))));
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(Some(500), 20), ms(1_000));

    let readers = live.captures().delays().readers();
    let [reader] = readers.as_slice() else {
        panic!("one value is followed: {readers:?}");
    };
    assert_eq!((reader.role(), reader.name()), (ROLE, CURRENT));
    let span = TickSpan::new(ms(0), ms(2_000)).expect("a span");
    live.captures().delays().drawn(Frame { begun: ms(1_005), done: ms(1_009), span }, |_| true);
    let delay = reader.delay(ms(1_010)).expect("a value came");
    assert_eq!(delay.to_pc, None, "the live values tell no way from the device");
    assert_eq!(delay.to_store.median, Nanos::new(2_000_000));
    assert_eq!(delay.behind.median, Nanos::new(9_000_000));

    drop(feeder);
    assert!(live.captures().delays().readers().is_empty(), "nothing follows it any more");
}

#[test]
fn a_value_a_panel_makes_itself_is_no_source() {
    let live = live().timed(Arc::new(|| Tick(0)));
    let mut feeder = feeder(&live, EVERY);
    feeder.put("plug.power", OwnValue::Power(Watt::milli(5_u32)), ms(1_000));
    assert!(live.captures().delays().readers().is_empty());
}

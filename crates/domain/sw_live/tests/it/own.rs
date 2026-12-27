//! The values a panel makes itself.

use crate::bench::{CURRENT, EVERY, after, current, currents, definition, feeder, gaps, item, live, ms, read, ticks, unknown_from};
use sw_live::OwnValue;
use sw_live::own::ReadingUnit;
use ww_si::prefix::Micro;
use ww_si::units::Watt;
use ww_si::{AnyQuantityOwned, Fixed, Volt};

fn power(milli: u32) -> OwnValue {
    OwnValue::Power(ww_si::Watt::milli(milli))
}

fn volts(milli: i32) -> OwnValue {
    OwnValue::Reading(Box::new(AnyQuantityOwned::from(Volt::milli(milli))))
}

#[test]
fn each_kind_of_value_is_on_a_track_of_its_name() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.put("meter.power", power(2_500), ms(10));
    feeder.put("gpio[1].pin[3].level", OwnValue::Level(true), ms(10));
    feeder.put("adc[0].samples#2", volts(-1_200), ms(10));
    assert_eq!(read(&live, "meter.power"), [(ms(10), Fixed::<Watt, Micro, i64>::new(2_500_000))]);
    assert_eq!(read(&live, "gpio[1].pin[3].level"), [(ms(10), 1_u8)]);
    assert_eq!(read(&live, "adc[0].samples#2"), [(ms(10), Fixed::<ReadingUnit, Micro, i64>::new(-1_200_000))]);

    let lane = live.track(&item("meter.power")).expect("a track");
    assert_eq!(definition(&live, lane.run, lane.track).label, "meter.power");
}

#[test]
fn a_level_read_again_at_once_is_not_lost() {
    let live = live();
    let mut feeder = feeder(&live, ww_si::Millis::new(500));
    let levels = [(0, false), (500, true), (530, false), (540, true)];
    for (at, high) in levels {
        feeder.put("pin", OwnValue::Level(high), ms(at));
    }
    let expected = levels.map(|(at, high)| (ms(at), u8::from(high)));
    assert_eq!(read(&live, "pin"), expected);
}

#[test]
fn a_power_stands_where_the_samples_it_is_computed_from_stand() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    for n in 0..1_000_i32 {
        let at = ms(i64::from(n) * 3);
        feeder.take(&current(None, n), at);
        feeder.put("power", power(n.unsigned_abs()), at);
    }
    assert_eq!(ticks::<Fixed<Watt, Micro, i64>>(&live, "power"), currents(&live));
}

#[test]
fn a_miss_leaves_a_gap_from_its_time_to_the_next_value() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.miss("pin", ms(0));
    feeder.put("pin", OwnValue::Level(true), ms(1_000));
    feeder.miss("pin", ms(1_500));
    feeder.miss("pin", ms(2_000));
    assert_eq!(unknown_from(&live, "pin"), Some(ms(1_500)), "the level held until then");
    feeder.put("pin", OwnValue::Level(true), ms(2_500));
    assert_eq!(gaps(&live, "pin"), [(ms(1_500), ms(2_500))]);
    feeder.miss("pin", ms(2_000));
    assert_eq!(unknown_from(&live, "pin"), Some(after(ms(2_500))), "never before the last value");
}

#[test]
fn a_name_keeps_its_kind_and_its_unit() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.put("channel", volts(1_000), ms(0));
    feeder.put("channel", OwnValue::Reading(Box::new(AnyQuantityOwned::from(ww_si::Watt::milli(5_u32)))), ms(100));
    feeder.put("channel", OwnValue::Level(true), ms(200));
    feeder.put("channel", volts(2_000), ms(300));
    assert_eq!(ticks::<Fixed<ReadingUnit, Micro, i64>>(&live, "channel"), [0, 300]);
}

#[test]
fn no_number_is_passed_over() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.put("power", OwnValue::Power(ww_si::Watt::base(f32::NAN)), ms(0));
    assert_eq!(live.track(&item("power")), None);
    feeder.take(&current(None, 1), ms(0));
    assert!(gaps(&live, CURRENT).is_empty());
}

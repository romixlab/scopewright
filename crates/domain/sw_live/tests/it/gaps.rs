//! What leaves a gap.

use crate::bench::{
    CURRENT, EVERY, SUPPLY, VOLTAGE, after, api, current, currents, feeder, gaps, item, live, missed, ms, other_api, supply, unknown_from,
    voltage,
};
use sw_fake_device::Supply;
use sw_live::OwnValue;
use sw_tree::Change;
use ww_si::Watt;

/// What ends or breaks a link.
fn breaks() -> [Change; 3] {
    [Change::Disconnected, Change::Ended, Change::Failed("no answer".to_owned())]
}

#[test]
fn a_broken_link_leaves_a_gap_from_the_last_value_on() {
    for broken in breaks() {
        let live = live();
        let mut feeder = feeder(&live, EVERY);
        feeder.take(&current(None, 1), ms(1_000));
        feeder.take(&supply(None, Supply::Host), ms(1_000));
        feeder.take(&broken, ms(1_500));
        assert_eq!(unknown_from(&live, SUPPLY), Some(after(ms(1_000))), "{broken:?}: the value holds no longer");
        feeder.take(&Change::Resumed, ms(4_000));
        feeder.take(&current(None, 2), ms(4_010));
        feeder.take(&supply(None, Supply::Host), ms(4_020));
        assert_eq!(gaps(&live, CURRENT), [(after(ms(1_000)), ms(4_010))], "{broken:?}");
        assert_eq!(gaps(&live, SUPPLY), [(after(ms(1_000)), ms(4_020))], "{broken:?}: the same value again ends it");
        assert_eq!(unknown_from(&live, SUPPLY), None);
        assert_eq!(currents(&live), [1_000, 4_010], "the track goes on");
    }
}

#[test]
fn a_gap_told_twice_is_one_gap() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(None, 1), ms(1_000));
    feeder.take(&supply(None, Supply::Host), ms(1_000));
    for broken in breaks() {
        feeder.take(&broken, ms(1_500));
    }
    feeder.reached(&api());
    feeder.reached(&api());
    feeder.take(&Change::Up, ms(4_000));
    feeder.take(&current(None, 2), ms(4_010));
    feeder.take(&supply(None, Supply::Jack), ms(4_010));
    assert_eq!(gaps(&live, CURRENT), [(after(ms(1_000)), ms(4_010))]);
    assert_eq!(gaps(&live, SUPPLY), [(after(ms(1_000)), ms(4_010))]);
}

#[test]
fn lost_updates_leave_a_gap_in_their_level_alone() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    let power = |watts: u32| OwnValue::Power(Watt::milli(watts));
    feeder.take(&current(None, 1), ms(1_000));
    feeder.take(&voltage(None, 5_000), ms(1_000));
    feeder.take(&supply(None, Supply::Host), ms(1_000));
    feeder.put("rail[0].power", power(5), ms(1_000));
    feeder.take(&missed("rail[0]"), ms(1_020));
    assert_eq!(
        unknown_from(&live, "rail[0].power"),
        Some(after(ms(1_000))),
        "the panel's own value of that level too"
    );
    feeder.take(&current(None, 2), ms(1_100));
    feeder.take(&voltage(None, 5_100), ms(1_100));
    let gap = [(after(ms(1_000)), ms(1_100))];
    assert_eq!(gaps(&live, CURRENT), gap);
    assert_eq!(gaps(&live, VOLTAGE), gap);
    assert_eq!(unknown_from(&live, SUPPLY), None, "another level");

    feeder.take(&missed(""), ms(1_120));
    assert_eq!(unknown_from(&live, SUPPLY), Some(after(ms(1_000))), "the root's own item");
}

#[test]
fn a_device_that_starts_again_goes_on_after_a_gap() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(Some(60_000), 1), ms(1_000));
    feeder.put("power", OwnValue::Power(Watt::milli(5_u32)), ms(1_000));
    feeder.take(&current(Some(59_100), 2), ms(1_010));
    assert!(gaps(&live, CURRENT).is_empty(), "a value 900 ms late is no restart");
    feeder.take(&current(Some(40), 3), ms(3_000));
    feeder.take(&current(Some(140), 4), ms(3_100));
    assert_eq!(currents(&live), [1_000, 3_000, 3_100], "nothing is emptied");
    assert_eq!(gaps(&live, CURRENT), [(after(ms(1_000)), ms(3_000))]);
    assert_eq!(unknown_from(&live, "power"), Some(after(ms(1_000))));
}

#[test]
fn a_device_with_another_api_goes_on_only_where_that_api_has_the_item() {
    let live = live();
    let mut feeder = feeder(&live, EVERY);
    feeder.take(&current(None, 1), ms(1_000));
    feeder.take(&Change::Disconnected, ms(1_100));
    feeder.reached(&other_api());
    feeder.take(&current(None, 2), ms(2_000));
    assert_eq!(live.track(&item(CURRENT)), None, "the bytes mean something else now");
    feeder.reached(&api());
    feeder.take(&current(None, 3), ms(3_000));
    assert_eq!(currents(&live).last(), Some(&3_000));
}

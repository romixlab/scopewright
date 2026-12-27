//! What a lane draws and says.

use crate::stand::{Gpu, Panels, Stand, Wanted, current, level, opened, power, said, settle, window};
use egui_kittest::Harness;
use eventfull_timeline::small::LaneState;
use sw_commands::Tick;
use sw_live::LiveItem;
use sw_live_testkit::ROLE;
use sw_panels::LaneLooks;

const NOT_READ: &str = "Not read from the device yet";

/// egui panics on a text in a font it has not bound: only the timeline bound those of the lanes before.
#[test]
fn a_panel_in_a_window_without_a_timeline_draws_from_its_first_frame() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = opened(&stand, Wanted::current(), LaneLooks::default(), Gpu::Wgpu);
    settle(&mut h);
    assert_eq!(h.state().first().state, LaneState::Live);
}

#[test]
fn a_lane_waits_until_the_device_sent_a_value() {
    let mut stand = Stand::new();
    let mut h = window(&stand);
    assert_eq!((said(&h).as_str(), &h.state().first().state), (NOT_READ, &LaneState::Waiting));
    assert!(h.state().first().newest.is_none());

    stand.measure(480);
    settle(&mut h);
    let shown = h.state().first();
    let newest = shown.newest.as_ref().expect("a value came");
    assert_eq!((newest.tick, &shown.state), (stand.now(), &LaneState::Live));
    assert!(said(&h).starts_with(&newest.text), "{}", said(&h));
}

#[test]
fn a_lane_says_its_lowest_and_highest_value() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let h = window(&stand);
    let extremes = h.state().first().extremes.clone().expect("eight values");
    assert!(extremes.lowest < extremes.highest, "{extremes:?}");
    assert!(said(&h).ends_with(&extremes.text), "{}", said(&h));
}

#[test]
fn a_lost_link_makes_the_lane_quiet_and_keeps_its_values() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    let last = stand.now();
    stand.lose();
    stand.move_on(4_000_000_000);
    settle(&mut h);
    let shown = h.state().first();
    assert_eq!(shown.state, LaneState::Quiet);
    assert_eq!(shown.newest.as_ref().map(|newest| newest.tick), Some(last));
}

/// Longer than a lane shows before anyone chose a span.
const PAST_THE_WINDOW: i64 = 20_000_000_000;

/// A window with the lane of a pin's level.
fn of_level(stand: &Stand) -> Harness<'static, Panels> {
    of(stand, level())
}

/// A window with the lane of `item`.
fn of(stand: &Stand, item: LiveItem) -> Harness<'static, Panels> {
    let lane = Wanted { item, ..Wanted::current() };
    let mut h = opened(stand, lane, LaneLooks::default(), Gpu::Wgpu);
    settle(&mut h);
    h
}

/// The state, the newest value and the extremes of the lane in `h`.
fn shows(h: &Harness<'static, Panels>) -> (LaneState, Option<f64>, bool) {
    let shown = h.state().first();
    (shown.state.clone(), shown.newest.as_ref().and_then(|newest| newest.value), shown.extremes.is_some())
}

#[test]
fn a_state_that_holds_since_before_the_window_is_shown() {
    let mut stand = Stand::new();
    stand.compute_power();
    let mut open = of(&stand, power());
    stand.hold(PAST_THE_WINDOW);
    settle(&mut open);
    let opened_later = of(&stand, power());
    for h in [open, opened_later] {
        assert_eq!(shows(&h), (LaneState::Live, Some(5.0), true), "{}", said(&h));
    }
}

/// Nothing tells a panel that a pin changed: its level is known only as long as it is read.
#[test]
fn a_level_nobody_reads_again_goes_quiet() {
    let mut stand = Stand::new();
    stand.read_high();
    let mut h = of_level(&stand);
    stand.hold(PAST_THE_WINDOW);
    settle(&mut h);
    assert_eq!(shows(&h), (LaneState::Quiet, Some(1.0), false), "{}", said(&h));
}

#[test]
fn a_state_read_again_unchanged_goes_on() {
    let mut stand = Stand::new();
    for _ in 0..20 {
        stand.read_high();
    }
    assert_eq!(shows(&of_level(&stand)), (LaneState::Live, Some(1.0), true));
}

#[test]
fn a_state_lost_before_the_window_is_live_again_from_an_equal_value_on() {
    let mut stand = Stand::new();
    stand.read_high();
    stand.lose();
    stand.move_on(PAST_THE_WINDOW);
    let mut h = of_level(&stand);
    let (state, _, has_extremes) = shows(&h);
    assert_eq!((state, has_extremes), (LaneState::Quiet, false), "{}", said(&h));
    stand.read_high();
    settle(&mut h);
    assert_eq!(shows(&h), (LaneState::Live, Some(1.0), true));
}

#[test]
fn a_lane_is_live_between_two_samples_and_quiet_after_a_while() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    for (later, state) in [
        (10_000_000, LaneState::Live),
        (1_990_000_000, LaneState::Live),
        (1_000_000, LaneState::Quiet),
    ] {
        stand.move_on(later);
        settle(&mut h);
        assert_eq!(h.state().first().state, state, "{later} ns on");
    }
    stand.measure(900);
    settle(&mut h);
    assert_eq!(h.state().first().state, LaneState::Live, "a new value");
}

#[test]
fn a_sample_does_not_hold_past_the_window() {
    let mut stand = Stand::new();
    stand.measure(480);
    let mut h = window(&stand);
    stand.move_on(PAST_THE_WINDOW);
    settle(&mut h);
    let (state, _, has_extremes) = shows(&h);
    assert_eq!((state, has_extremes), (LaneState::Quiet, false), "{}", said(&h));
}

/// The state of `lane` over a meter that is read, and what the lane says.
fn stands(lane: Wanted, gpu: Gpu) -> (LaneState, String) {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = opened(&stand, lane, LaneLooks::default(), gpu);
    settle(&mut h);
    let said = said(&h);
    (h.state().first().state.clone(), said)
}

#[test]
fn what_the_panel_says_comes_before_every_other_reason() {
    let why = "This firmware does not have it";
    let lane = Wanted { refused: Some(why), ..Wanted::current() };
    assert_eq!(stands(lane, Gpu::Without), (LaneState::Refused(why.to_owned()), why.to_owned()));
}

#[test]
fn a_window_without_wgpu_says_so() {
    let why = eventfull_gpu::NoWgpu.to_string();
    assert_eq!(stands(Wanted::current(), Gpu::Without), (LaneState::Refused(why.clone()), why));
}

#[test]
fn one_value_too_many_says_what_to_do() {
    let mut stand = Stand::new();
    stand.fill();
    stand.measure(480);
    let h = window(&stand);
    assert_eq!(said(&h), "256 values are followed already. Close a panel.");
}

#[test]
fn a_field_the_value_does_not_have_is_named() {
    let (state, said) = stands(Wanted { field: Some("peak"), ..Wanted::current() }, Gpu::Wgpu);
    assert!(matches!(state, LaneState::NoField | LaneState::NotANumber), "{state:?}");
    assert!(said.contains("`peak`"), "{said}");
}

#[test]
fn a_value_no_device_sends_waits() {
    let item = LiveItem { role: ROLE.to_owned(), name: "rail[1].current".to_owned() };
    let (state, said) = stands(Wanted { item, ..Wanted::current() }, Gpu::Wgpu);
    assert_eq!((state, said.as_str()), (LaneState::Waiting, NOT_READ));
}

#[test]
fn the_live_track_of_a_value_is_the_one_a_recording_has() {
    let mut stand = Stand::new();
    let recorded = stand.record_eight();
    let live = stand.commands.live().expect("a store in memory");
    let track = live.track(&current()).expect("the meter was read");
    assert_eq!(track.track, recorded.track);
    assert_ne!(stand.now(), Tick(0));
}

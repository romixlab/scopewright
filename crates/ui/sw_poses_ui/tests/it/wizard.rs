//! The wizard that finds what moves a joint, driven by clicks: live, on a marked piece, with noise, with two tracks.

use crate::arm::{MILLISECOND, Viewed, record};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{SelectionOwned, SessionTime, TimeRange};
use sw_capture::Tick;
use sw_panel_testkit::{Bench, HeldClock, shows, until};
use sw_poses_api::{PoseUnit, Sense};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Millis, Nanos};

/// Samples a second.
const RATE: u32 = 20;
/// When the moves are recorded, in milliseconds.
const BEGINS: i64 = 100_000;
/// How long each is recorded, in milliseconds.
const LASTS: i64 = 10_000;

/// Ten seconds of a number at `from` that goes `way` in two seconds, stays there for two and comes back in two.
fn there_and_back(from: f64, way: f64) -> Vec<f64> {
    let share = |sample: u32| {
        let second = f64::from(sample) / f64::from(RATE);
        ((second - 2.0) / 2.0).clamp(0.0, 1.0) - ((second - 6.0) / 2.0).clamp(0.0, 1.0)
    };
    (0..10 * RATE).map(|sample| (from + way * share(sample)).round()).collect()
}

/// Ten seconds of a number that does nothing but scatter.
fn noise() -> Vec<f64> {
    let scattered = |sample: u32| {
        let mixed = (sample + 1).wrapping_mul(0x9e37_79b9);
        let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85eb_ca6b);
        f64::from((mixed ^ (mixed >> 13)) % 13)
    };
    (0..10 * RATE).map(scattered).collect()
}

/// Records `tracks` of the device `hip` from [BEGINS] on.
fn recorded(view: &Viewed, tracks: &[(&str, Vec<f64>)]) {
    let captures = view.bench.commands.captures();
    let clock = captures.file_clock(3);
    record(&view.bench, (3, clock), ("hip", RATE), tracks);
    captures.place_file(clock, Tick(BEGINS * MILLISECOND)).expect("placed");
}

/// The person marks the time of the moves on the timeline.
fn mark(view: &Viewed) {
    let at = |milliseconds: i64| SessionTime::new(Nanos::new(milliseconds * MILLISECOND));
    let range = TimeRange::new(at(BEGINS), at(BEGINS + LASTS)).expect("in order");
    let selection = SelectionOwned {
        items: MaxLen::default(),
        range: Some(range),
        tracks: MaxLen::default(),
    };
    let served = view.bench.commands.clone().served();
    block_on(served.view().select(&CallContext::local(), selection)).expect("marked");
}

/// Draws until some text of the window holds `part`.
fn sees(view: &mut Viewed, part: &str) {
    until(&mut view.h, part, |h| shows(h, part));
}

fn open(view: &mut Viewed) {
    view.click("shoulder");
    view.click("Find it by a move");
    sees(view, "Find what moves shoulder");
    sees(view, "never moves a motor");
}

#[test]
fn a_move_made_live_is_found_taken_and_undone() {
    let clock = Arc::new(HeldClock::at(Nanos::new(BEGINS * MILLISECOND)));
    let mut view = Viewed::unbound_in(Bench::start_on_clock(clock.clone()));
    open(&mut view);
    view.click("Start");
    sees(&mut view, "Hold shoulder still");
    clock.advance(Millis::new(1_500));
    sees(&mut view, "Turn shoulder by about 90°");
    clock.advance(Millis::new(8_500));
    // 50 turns of the motor for one of the joint, the other way round
    recorded(&view, &[("encoder", there_and_back(1_000.0, -51_200.0)), ("supply", noise())]);
    view.click("It is back");
    view.says(&["hip/encoder", "-1", "50", "counts, 4096 for a turn", "1.76°", "a guess"]);
    sees(&mut view, "The ghost is the robot with this binding");
    assert!(view.set().joints.is_empty(), "nothing is bound before it is taken");

    view.click("Take it");
    // the list is back with the joint bound
    sees(&mut view, "Unbind");
    let set = view.set();
    let binding = set.joints.first().expect("the shoulder is bound");
    assert_eq!((binding.joint.as_str(), binding.source.path.as_str()), ("shoulder", "encoder"));
    assert_eq!((binding.sense, binding.unit), (Sense::Against, Some(PoseUnit::Count)));
    assert_eq!((binding.ratio, binding.counts_per_turn), (50.0, Some(Count::new(4_096))));
    let served = view.bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("one step");
    assert!(view.set().joints.is_empty(), "one undo takes it back");
}

#[test]
fn noise_in_a_marked_piece_is_nothing_that_moved() {
    let mut view = Viewed::unbound();
    recorded(&view, &[("supply", noise())]);
    mark(&view);
    open(&mut view);
    view.click("Use the marked piece");
    sees(&mut view, "Nothing moved");
    sees(&mut view, "Numbers looked at: 1");
    assert!(!shows(&view.h, "Take it"), "there is nothing to take");
    view.click("Try again");
    sees(&mut view, "Move by");
    view.click("Refuse");
    sees(&mut view, "Find it by a move");
    assert!(view.set().joints.is_empty());
}

#[test]
fn two_tracks_that_moved_are_named_and_the_other_can_be_taken() {
    let mut view = Viewed::unbound();
    recorded(&view, &[("encoder", there_and_back(0.0, 51_200.0)), ("twin", there_and_back(0.0, -49_000.0))]);
    mark(&view);
    open(&mut view);
    view.click("Use the marked piece");
    sees(&mut view, "2 numbers moved with the joint");
    assert!(view.set().joints.is_empty(), "nothing is bound by looking");
    // the encoder fits a common gear better, so it is the one chosen at first
    view.click("hip/twin");
    view.says(&["-1"]);
    view.click("Take it");
    sees(&mut view, "Unbind");
    let set = view.set();
    assert_eq!(set.joints.first().map(|bound| bound.source.path.as_str()), Some("twin"));
}

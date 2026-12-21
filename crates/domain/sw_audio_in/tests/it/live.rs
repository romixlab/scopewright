//! The live levels of the card: a window at a time while a meter shows them, and an end once none does.

use crate::{AT_96K, Bench, ROLE};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use sw_audio_in::Act;
use sw_audio_in::live::{Watched, levels};

/// More windows than may come unseen.
const WINDOWS: usize = 100;

fn recording() -> Bench {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    bench.act(Act::Format(Some(AT_96K))).expect("a format it takes");
    bench.act(Act::Record).expect("records");
    bench
}

#[test]
fn the_levels_go_on_while_a_meter_shows_them() {
    let bench = recording();
    let watched = Watched::default();
    let mut windows = Box::pin(levels(bench.api.clone(), ROLE.to_owned(), watched.clone()));
    for _ in 0..WINDOWS {
        watched.seen();
        let window = block_on(windows.next()).expect("goes on").expect("levels");
        assert_eq!(window.channels.len(), 2);
    }
    assert!(!watched.ran_out());
}

#[test]
fn the_levels_end_once_no_meter_shows_them() {
    let bench = recording();
    let watched = Watched::default();
    let windows = levels(bench.api.clone(), ROLE.to_owned(), watched.clone());
    let came = block_on(windows.count());
    assert!(came < WINDOWS, "{came} windows came unseen");
    assert!(watched.ran_out(), "it ended for want of a meter");
    watched.seen();
    assert!(watched.ran_out(), "a meter drawn later follows a new stream");
}

#[test]
fn a_role_with_no_device_says_so() {
    let bench = Bench::new(FakeEndpoint::umc202hd(), false);
    let mut windows = Box::pin(levels(bench.api.clone(), ROLE.to_owned(), Watched::default()));
    let refused = block_on(windows.next()).expect("an answer").expect_err("no device");
    assert!(refused.contains(ROLE), "{refused}");
}

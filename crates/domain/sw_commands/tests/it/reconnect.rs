//! A recording whose device leaves goes on once the same device is back (TL-4), and records no other in its place.

use crate::Bench;
use crate::hub::{plug, role};
use crate::record::{TURNS_MAX, gaps, of_pw0, record, recorded, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_devices_api::Hub as _;
use sw_fake_device::{FakeNumbers, FakePortwright, TICKS};

/// Lets the recorder run as long as a test waits for an item, and then tells how many the run `at` holds.
async fn settled(bench: &Bench, at: TapeRun) -> usize {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
    recorded(bench, at, 0).await.iter().map(Vec::len).sum()
}

#[tokio::test(start_paused = true)]
async fn a_stream_goes_on_after_its_device_was_away() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    tokio::time::advance(Duration::from_millis(5)).await;
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;

    bench.commands.unmount("pw0");
    assert_eq!(settled(&bench, tape).await, 1, "nothing comes while the device is away");
    tokio::time::advance(Duration::from_millis(20)).await;
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    let tracks = recorded(&bench, tape, 2).await;

    assert_eq!(tracks.len(), 1, "it goes on on its own track");
    let starts: Vec<i64> = tracks[0].iter().map(|(at, _)| *at).collect();
    assert_eq!(starts, [5_000_000, 25_000_000]);
    let lost = gaps(&bench, tape);
    let [(from, to)] = lost[0][..] else { panic!("one gap: {lost:?}") };
    assert!((5_000_000..25_000_000).contains(&from), "the gap starts after the last item: {from}");
    assert_eq!(to, 25_000_000, "and ends at the first that came again");
}

#[tokio::test(start_paused = true)]
async fn a_connection_replaced_at_once_is_recorded_on() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    recorded(&bench, tape, 2).await;
    bench.device.consoles()[0].receive("late");
    assert_eq!(settled(&bench, tape).await, 2, "the old connection is not listened to");
}

#[tokio::test(start_paused = true)]
async fn a_stop_while_the_device_is_away_ends_the_recording() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.commands.unmount("pw0");
    settled(&bench, tape).await;

    let capture = bench.served.capture();
    capture.stop(&Bench::person(), None).await.expect("it still records");
    assert_eq!(capture.state(&Bench::person()).await.expect("readable"), CaptureState::Idle);
    let back = Arc::new(FakePortwright::new());
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    back.consoles()[0].receive("again");
    assert_eq!(settled(&bench, tape).await, 1, "the device's return starts nothing");
}

#[tokio::test(start_paused = true)]
async fn another_device_under_the_role_is_not_recorded() {
    let bench = Bench::new();
    let (a, first) = plug(&bench, "A");
    let hub = bench.served.hub();
    let cx = Bench::person();
    hub.connect(&cx, role("portwright0")).await.expect("A has it");
    let spec = RecordSpecOwned {
        sources: Some(sources("portwright0", &["console[0].received"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");
    first.consoles()[0].receive("mine");
    recorded(&bench, tape, 1).await;

    bench.hub.unplug(&a);
    let (_, second) = plug(&bench, "B");
    hub.connect(&cx, role("portwright0")).await.expect("B has it");
    second.consoles()[0].receive("other");
    assert_eq!(settled(&bench, tape).await, 1, "the track is A's");
}

#[tokio::test(start_paused = true)]
async fn a_stream_the_device_ended_itself_is_not_opened_again() {
    let bench = Bench::new();
    bench.commands.mount("nb0", Arc::new(FakeNumbers::new())).expect("nb0 is a role");
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &["burst"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("a tape");
    let ticks = usize::try_from(TICKS).expect("a few ticks");
    assert_eq!(settled(&bench, tape).await, ticks, "its items came once: the device stayed");
}

//! The streams of the module in a slot of a device are sources of that device (DEV-40): listed, recorded and read as its own,
//! and never taken from the next module in the slot.

use crate::Bench;
use crate::changes::Follower;
use crate::hub::role;
use crate::readings::{follow, until};
use crate::record::{TURNS_MAX, record, recorded, sources, track, tracks};
use crate::slots::{ROLE, boxed};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SourceRefOwned, TapeRun, TrackRef};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::{Capture as _, CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_device_capture::{DeviceSource, MODULE_DIMENSION};
use sw_devices_api::Hub as _;
use sw_fake_box::FakeModule;
use sw_session_api::{ChangeKind, InputState, SourceKind};
use wire_weaver::by_path::ByPath as _;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// The paths and kinds of the sources of the box.
async fn listed(bench: &Bench) -> Vec<(String, SourceKind)> {
    let all = crate::sources::sources(bench).await.into_iter();
    let of_box = all.filter(|listed| listed.source.role.0.as_str() == ROLE);
    of_box.map(|listed| (listed.source.path.as_str().to_owned(), listed.kind)).collect()
}

/// A recording of the streams of the box at `paths`.
fn of_box(paths: &[&str]) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources(ROLE, paths)),
        onto: RecordOntoOwned::Gathering,
    }
}

/// Lets the recorder run as long as a test waits for an item, then tells how many the run `at` holds.
async fn settled(bench: &Bench, at: TapeRun) -> usize {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
    recorded(bench, at, 0).await.iter().map(Vec::len).sum()
}

/// The module and its version each track of the run `at` is of, with the track.
fn modules(bench: &Bench, at: TapeRun) -> Vec<(String, TrackRef)> {
    let described = bench.commands.captures().store().described(at.run).expect("described");
    let of_module = described.tracks.values().filter_map(|def| {
        let module = def.dimensions.iter().find(|dimension| dimension.name == MODULE_DIMENSION)?;
        Some((module.value.clone(), TrackRef { run: at.run, track: track_def_id(def) }))
    });
    of_module.collect()
}

/// The numbers a track of `beats` holds.
fn beats(bench: &Bench, at: TrackRef) -> Vec<u32> {
    let (items, _) = track(bench, at);
    items.iter().map(|(_, item)| u32::from_ww_bytes_owned(item).expect("a count")).collect()
}

#[tokio::test(start_paused = true)]
async fn a_module_adds_its_streams_to_the_sources_of_its_device() {
    let (bench, device) = boxed().await;
    let own = vec![("beats".to_owned(), SourceKind::Port)];
    assert_eq!(listed(&bench).await, own, "empty slots add nothing");

    device.hub().mount(FakeModule::cast());
    device.ext()[1].mount(FakeModule::tone());
    let with = listed(&bench).await;
    let paths: Vec<_> = with.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["beats", "hub.beats", "hub.load", "ext.right.beats", "ext.right.load"]);

    device.hub().unmount();
    device.ext()[1].unmount();
    assert_eq!(listed(&bench).await, own, "they go with their modules");
}

#[tokio::test(start_paused = true)]
async fn a_slot_that_fills_or_empties_changes_the_sources() {
    let (bench, device) = boxed().await;
    let mut follower = Follower::on(&bench, &Bench::agent()).await;
    settle().await;
    follower.seen();
    device.hub().mount(FakeModule::cast());
    assert_eq!(follower.next().await, ChangeKind::Sources, "its streams came");
    device.hub().unmount();
    assert_eq!(follower.next().await, ChangeKind::Sources, "its streams went");
}

/// Lets what runs beside the test go as far as it does.
async fn settle() {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_stream_of_a_module_is_recorded_beside_the_devices_own() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let tape = record(&bench, of_box(&["beats", "hub.beats", "hub.load"])).await.expect("a tape");
    device.beat(7);
    cast.beat(42);
    cast.work(9);
    settled(&bench, tape).await;
    assert_eq!(tracks(&bench, tape).len(), 3, "one track each");
    let of_module = modules(&bench, tape);
    let names: Vec<_> = of_module.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["fake_cast 1.0.0"; 2], "the box's own track names no module");
    assert!(of_module.iter().any(|(_, at)| beats(&bench, *at).last() == Some(&42)));

    let described = bench.commands.captures().store().described(tape.run).expect("described");
    let def = described.tracks.values().find(|def| def.label == "hub.beats").expect("its track");
    let read = DeviceSource::stored(def, cast.api().expect("a model")).expect("it reads").expect("a device's");
    assert_eq!(
        (read.role.as_str(), read.module.as_deref()),
        (ROLE, Some("fake_cast 1.0.0")),
        "as a saved tape tells it"
    );
}

#[tokio::test(start_paused = true)]
async fn a_module_that_comes_back_is_recorded_on() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let tape = record(&bench, of_box(&["hub.beats"])).await.expect("a tape");
    cast.beat(1);
    let before = settled(&bench, tape).await;
    tokio::time::advance(Duration::from_millis(5)).await;
    device.hub().unmount();
    assert_eq!(settled(&bench, tape).await, before, "nothing comes from an empty slot");

    tokio::time::advance(Duration::from_millis(5)).await;
    let back = FakeModule::cast();
    back.beat(2);
    device.hub().mount(back);
    assert_eq!(settled(&bench, tape).await, before + 1);
    let [(_, at)] = modules(&bench, tape)[..] else {
        panic!("one track")
    };
    assert_eq!(beats(&bench, at).last(), Some(&2), "on its own track");
}

#[tokio::test(start_paused = true)]
async fn another_module_ends_the_recording_of_the_one_before_with_why() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let tape = record(&bench, of_box(&["beats", "hub.beats"])).await.expect("a tape");
    cast.beat(1);
    let before = settled(&bench, tape).await;
    let [(_, old)] = modules(&bench, tape)[..] else {
        panic!("one track")
    };

    tokio::time::advance(Duration::from_millis(5)).await;
    let tone = FakeModule::tone();
    tone.beat(99);
    device.hub().mount(tone);
    assert_eq!(settled(&bench, tape).await, before, "nothing of the next one is on the tape");
    let why = bench.commands.why_stopped(old, bench.commands.now()).expect("it ended");
    assert_eq!(why, "Recording ended: another module was loaded in this slot of the device.");
    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert!(matches!(state, CaptureState::Recording { .. }), "the box's own stream records on: {state:?}");

    record(&bench, of_box(&["hub.beats"])).await.expect("the next one joins");
    settled(&bench, tape).await;
    let both = modules(&bench, tape);
    assert_eq!(both.len(), 2, "on a track of its own: {both:?}");
    let next = both.iter().find(|(name, _)| name == "fake_cast 2.0.0").expect("it names its version");
    assert_eq!(beats(&bench, next.1), [99]);
}

#[tokio::test(start_paused = true)]
async fn a_level_of_a_module_is_read_until_its_slot_is_empty() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let load: Vec<SourceRefOwned> = sources(ROLE, &["hub.load"]).into_inner();
    let mut readings = follow(&bench, &Bench::person(), load).await.expect("followed");
    cast.work(12);
    let reading = until(&mut readings, |reading| !reading.channels.is_empty()).await;
    assert_eq!(reading.state, InputState::Listening);
    device.hub().unmount();
    until(&mut readings, |reading| reading.state != InputState::Listening).await;
    device.hub().mount(Arc::<FakeModule>::clone(&cast));
    until(&mut readings, |reading| reading.state == InputState::Listening && !reading.channels.is_empty()).await;
}

#[tokio::test(start_paused = true)]
async fn a_module_is_recorded_on_after_its_device_was_unplugged() {
    let (bench, device) = boxed().await;
    let cast = FakeModule::cast();
    device.hub().mount(cast.clone());
    let tape = record(&bench, of_box(&["hub.beats"])).await.expect("a tape");
    cast.beat(1);
    let before = settled(&bench, tape).await;
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.disconnect(&cx, role(ROLE)).await.expect("connected");
    assert_eq!(settled(&bench, tape).await, before);
    tokio::time::advance(Duration::from_millis(5)).await;
    cast.beat(2);
    hub.connect(&cx, role(ROLE)).await.expect("found still");
    assert_eq!(settled(&bench, tape).await, before + 1);
    let [(_, at)] = modules(&bench, tape)[..] else {
        panic!("one track")
    };
    assert_eq!(beats(&bench, at).last(), Some(&2));
}

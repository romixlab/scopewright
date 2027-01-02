//! A lane's light says "live: being recorded" while its track takes what comes, and goes out once it stopped, though
//! the recording's run is written on until the project is saved (TL-362). While its device is away it says "waiting". One
//! that does not go on once the device is back says so, with a sign that tries again (TL-4).

use crate::session::TestSession;
use crate::{State, harness_stepped};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{FakeEndpoint, FakeStep, UMC202HD_ID};
use eventfull_view::status::LaneState;
use std::sync::Arc;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_api::sw_session_api::{InputState, Inputs as _, Session as _};
use sw_fake_device::{FakePortwright, Refusing};
use sw_record_testkit::{BUS, Bench, POWER, SOUND, source};
use sw_timeline_ui::TimelinePanel;
use ww_api::prelude::MaxLen;
use ww_si::{Fixed, Second};

/// A window with room for each lane's light.
const TALL: [f32; 2] = [900.0, 900.0];
/// Blocks of 10 ms the card delivers first.
const BLOCKS: u64 = 20;

/// The lanes of a take: its sound and what happened to the card.
const CARD: [&str; 2] = ["UMC202HD 192k", "UMC202HD 192k.events"];
/// Frames a light has to change in, were it to.
const CHANGES_WITHIN_FRAMES: usize = 30;

fn current() -> SourceRefOwned {
    source(POWER, "plug.current")
}

fn serial() -> SourceRefOwned {
    source(BUS, "uart[0].rx")
}

fn sound() -> SourceRefOwned {
    source(SOUND, "samples")
}

/// The timeline over the session of `bench`.
fn timeline(bench: &Bench) -> Harness<'static, State> {
    let session = TestSession::settled(bench.commands.clone(), bench.tasks.clone());
    harness_stepped(session, TimelinePanel::default(), (TALL, 1.0 / 60.0))
}

/// Records `sources`, each with something on its track.
fn records(bench: &Bench, sources: Vec<SourceRefOwned>) {
    bench.record(sources);
    bench.power.plug().measure(Fixed::new(120));
    bench.bus.uarts()[0].receive(Second::micro(1), b"hello");
    bench.release(BLOCKS);
}

/// Stops `sources` alone.
fn stop(bench: &Bench, sources: Vec<SourceRefOwned>) {
    let sources = Some(MaxLen::new(sources).expect("few sources"));
    futures_lite::future::block_on(bench.api.capture().stop(&bench.api.cx(), sources)).expect("stops");
}

/// The recorded lanes whose state is as `picked` says, by name, sorted.
fn said(bench: &Bench, h: &Harness<'_, State>, picked: fn(&LaneState) -> bool) -> Vec<(String, LaneState)> {
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let page = futures_lite::future::block_on(bench.api.capture().tracks(&bench.api.cx(), filter, None, 100)).expect("listed");
    let state = |track| h.state().panel.lane_state(track).filter(|state| picked(state)).cloned();
    let lanes = page.tracks.iter().filter_map(|t| Some((t.name.to_string(), state(t.track.track)?)));
    let mut lanes: Vec<_> = lanes.collect();
    lanes.sort_by(|(a, _), (b, _)| a.cmp(b));
    // the takes of a card share its lanes
    lanes.dedup_by(|(a, _), (b, _)| a == b);
    lanes
}

/// The names of the recorded lanes that say they are being recorded, sorted.
fn live(bench: &Bench, h: &Harness<'_, State>) -> Vec<String> {
    let lanes = said(bench, h, |state| *state == LaneState::Live);
    lanes.into_iter().map(|(name, _)| name).collect()
}

/// Frames, until the lanes that say they are being recorded are `names`; the card and the store have threads of their
/// own.
fn until_live(bench: &Bench, h: &mut Harness<'_, State>, names: &[&str]) {
    bench.until(&format!("{names:?} are live"), |bench| {
        h.step();
        live(bench, h) == names
    });
}

/// Frames, until the lanes that say they wait for their device are `names`; the line each says it with.
fn until_waiting(bench: &Bench, h: &mut Harness<'_, State>, names: &[&str]) -> Vec<String> {
    let mut lines = Vec::new();
    bench.until(&format!("{names:?} wait"), |bench| {
        h.step();
        let told = said(bench, h, |state| matches!(state, LaneState::Waiting { .. }));
        lines = told.iter().map(|(_, state)| state.line()).collect();
        told.iter().map(|(name, _)| name.as_str()).eq(names.iter().copied())
    });
    lines
}

/// Where the input `source` stands; none for one not listed.
fn state(bench: &Bench, source: &SourceRefOwned) -> Option<InputState> {
    let inputs = futures_lite::future::block_on(bench.api.session().inputs().list(&bench.api.cx())).expect("listed");
    inputs.iter().find(|input| input.source == *source).map(|input| input.state)
}

/// Whether the store still writes a run, as it does until the project is saved.
fn is_written(bench: &Bench) -> bool {
    !bench.commands.captures().store().snapshot().expect("the store is readable").runs.is_empty()
}

#[test]
fn a_stopped_recording_is_live_no_more() {
    let bench = Bench::new();
    records(&bench, vec![current(), serial()]);
    let mut h = timeline(&bench);
    until_live(&bench, &mut h, &["plug.current", "uart[0].rx"]);

    stop(&bench, vec![current()]);
    until_live(&bench, &mut h, &["uart[0].rx"]);

    bench.stop();
    until_live(&bench, &mut h, &[]);
    assert!(is_written(&bench), "the run is open until a save");
    assert!(h.query_by_label("live: being recorded").is_none(), "no light says it");
}

/// A recording whose device is away goes on by itself once it is back: its light says so, and for which device, until a
/// Stop.
#[test]
fn a_stream_says_it_waits_for_its_device_until_a_stop() {
    let bench = Bench::new();
    records(&bench, vec![current()]);
    let mut h = timeline(&bench);
    until_live(&bench, &mut h, &["plug.current"]);

    bench.commands.unmount(POWER);
    let lines = until_waiting(&bench, &mut h, &["plug.current"]);
    let begins = format!("waiting: for {POWER} since ");
    assert!(lines[0].starts_with(&begins) && lines[0].ends_with(" UTC"), "the device and since when: {lines:?}");
    assert!(live(&bench, &h).is_empty(), "nothing is recorded meanwhile");
    h.run_steps(CHANGES_WITHIN_FRAMES);
    assert_eq!(until_waiting(&bench, &mut h, &["plug.current"]), lines, "since the same time");

    bench.stop();
    until_waiting(&bench, &mut h, &[]);
    until_live(&bench, &mut h, &[]);
    assert!(is_written(&bench), "the run is open until a save");
}

/// The sign of a recording that did not go on.
const STOPPED: &str = "Recording stopped: record on";

/// A device that is back and opens no stream: the lane says why nothing is recorded, and a click on its sign tries again.
#[test]
fn a_stream_that_did_not_go_on_says_why_and_goes_on_by_a_click() {
    let bench = Bench::new();
    records(&bench, vec![current()]);
    let mut h = timeline(&bench);
    until_live(&bench, &mut h, &["plug.current"]);
    bench.commands.unmount(POWER);
    until_waiting(&bench, &mut h, &["plug.current"]);
    assert!(h.query_by_label(STOPPED).is_none(), "it goes on by itself");

    let back = Arc::new(FakePortwright::new());
    let refusing = Arc::new(Refusing::new(back.clone(), "the meter is off"));
    bench.commands.mount(POWER, refusing.clone()).expect("a role of its own");
    bench.until("the sign", |_| {
        h.step();
        h.query_by_label(STOPPED).is_some()
    });
    let failed = said(&bench, &h, |state| matches!(state, LaneState::Failed { .. }));
    let [(name, LaneState::Failed { reason })] = failed.as_slice() else {
        panic!("one lane: {failed:?}")
    };
    assert_eq!(name, "plug.current");
    assert!(reason.contains("did not open in 5 tries") && reason.contains("the meter is off"), "{reason}");

    refusing.allow();
    back.plug().measure(Fixed::new(130));
    h.get_by_label(STOPPED).click();
    until_live(&bench, &mut h, &["plug.current"]);
    assert!(h.query_by_label(STOPPED).is_none(), "nothing is left to try");
}

/// A take ends when its card goes: what is recorded is whole.
#[test]
fn a_take_the_card_cut_off_is_live_no_more() {
    let bench = Bench::with_card(FakeEndpoint::umc202hd().with_step(BLOCKS * 3, FakeStep::Gone));
    records(&bench, vec![sound()]);
    let mut h = timeline(&bench);
    until_live(&bench, &mut h, &CARD);
    bench.release(BLOCKS * 3);
    until_live(&bench, &mut h, &[]);
}

/// The lanes of an unplugged card say that it waits, as a stream's do. Back, the take that goes on is live.
#[test]
fn an_unplugged_card_waits_and_is_live_again_once_it_is_back() {
    let bench = Bench::new();
    records(&bench, vec![sound()]);
    let mut h = timeline(&bench);
    until_live(&bench, &mut h, &CARD);
    bench.sound.unplug(UMC202HD_ID).expect("the card is there");
    let lines = until_waiting(&bench, &mut h, &CARD);
    assert!(lines.iter().all(|line| line.starts_with(&format!("waiting: for {SOUND} since "))), "{lines:?}");
    assert_eq!(state(&bench, &sound()), Some(InputState::Waiting));
    assert!(live(&bench, &h).is_empty(), "the take ended");

    bench.sound.plug(UMC202HD_ID).expect("the card is known");
    bench.until("the next take", |bench| state(bench, &sound()) == Some(InputState::Recording));
    bench.release(BLOCKS);
    until_live(&bench, &mut h, &CARD);
    until_waiting(&bench, &mut h, &[]);
    bench.stop();
    until_live(&bench, &mut h, &[]);
}

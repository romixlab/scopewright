//! A stale result's lane offers to compute it again (TL-330): in the card of its light and in its menu; off with the
//! reason once it is up to date. One whose new result is refused stays, and a toast and its light say why.

use crate::record::Bench;
use crate::spectrogram::{choose, open_menu};
use crate::{HELD_AT_NS, State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::status::LaneState;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{
    Analyses as _, AnalysesByKind, JobStateOwned, Jobs as _, Operator, OperatorInfoOwned, OperatorSettingsOwned, RateInfoOwned,
    RateSettingsOwned, Session as _,
};
use sw_api_types::{TrackId, TrackRef};
use sw_capture_api::Capture as _;
use sw_settings::{AddedRun, AnalysisKind, AnalysisSettings};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos, Second};

/// Against a hang only: a rate of two chunks is counted well under a second.
const WAIT: Duration = Duration::from_secs(10);
/// The entry of the card and of the menu.
const LABEL: &str = "Compute again";

/// The session's one rate, once no job runs.
fn rate(bench: &Bench) -> Option<RateInfoOwned> {
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    bench.run(async {
        tokio::task::yield_now().await;
        let jobs = served.session().jobs().list(&cx).await.expect("listed");
        let listed = served.session().analyses().list(&cx).await.expect("listed").into_inner();
        let ended = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        AnalysesByKind::of(listed).rates.pop().filter(|_| ended)
    })
}

/// Steps the window and the session's jobs until `wanted` holds.
#[track_caller]
fn until(h: &mut Harness<'_, State>, bench: &Bench, wanted: impl Fn(&Harness<'_, State>) -> bool) {
    let started = Instant::now();
    while !wanted(h) {
        assert!(started.elapsed() < WAIT, "it never came: {:?}", h.state().panel.error());
        bench.run(tokio::task::yield_now());
        h.step();
    }
}

/// Whether the light of the lane of `track` says stale.
fn stale(h: &Harness<'_, State>, track: TrackId) -> bool {
    matches!(h.state().panel.lane_state(track), Some(LaneState::Stale { .. }))
}

/// Whether the light of the lane of `track` says it is neither stale nor being computed: up to date, it has none.
fn current(h: &Harness<'_, State>, track: TrackId) -> bool {
    h.state().panel.lane_state(track).is_none()
}

/// A rate counted live over a UART to the recording's stop, its window 2 s: its lane is drawn, and says stale.
fn stale_rate() -> (Bench, Harness<'static, State>, RateInfoOwned) {
    let bench = Bench::new();
    let tape = bench.record(&["uart[0].rx"]);
    let uart = &bench.device.uarts()[0];
    let receive = |at_us: u32| bench.send(tape, i64::from(at_us) * 1_000, |_| uart.receive(Second::micro(at_us), b"line\r\n"));
    receive(1_000_000);
    let (tracks, _) = bench.tracks(tape);
    let rx = TrackRef { run: tape, track: *tracks.first().expect("the rx track") };
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    let settings = RateSettingsOwned::every(Nanos::new(2_000_000_000), Nanos::new(1_000_000_000));
    bench
        .run(async { served.session().analyses().start(&cx, rx, None, settings.into()).await })
        .expect("begun");
    receive(3_000_000);
    // the last line takes its time on the wire: the recording stops after its end
    bench.clock.now_ns.store(3_100_000_000, Ordering::SeqCst);
    bench.run(async { served.capture().stop(&cx, None).await }).expect("a recording runs");
    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    until(&mut h, &bench, |_| rate(&bench).is_some());
    let first = rate(&bench).expect("counted");
    until(&mut h, &bench, |h| stale(h, first.output.track));
    settle(&mut h);
    (bench, h, first)
}

/// Waits for the rate computed in place of `first`, up to date, with the settings that one had.
#[track_caller]
fn computed_again(h: &mut Harness<'_, State>, bench: &Bench, first: &RateInfoOwned) {
    until(h, bench, |_| rate(bench).is_some_and(|rate| rate.output.run != first.output.run));
    let second = rate(bench).expect("counted");
    assert_eq!((&second.settings, second.output.track), (&first.settings, first.output.track));
    until(h, bench, |h| current(h, first.output.track));
    settle(h);
    assert_eq!(h.state().panel.error(), None);
    assert!(h.state().panel.lane_rect(first.output.track).is_some(), "its lane is drawn");
}

#[test]
fn the_card_of_a_stale_lanes_light_computes_it_again() {
    let (bench, mut h, first) = stale_rate();
    let light = h.state().panel.lane_light_rect(first.output.track).expect("its light").center();
    h.hover_at(light);
    // the card opens after egui's delay, at its place a frame after its first; a frame is 1/60 s
    h.run_steps(35);
    // the card stays as the pointer goes to its button
    let button = h.get_by_label(LABEL).rect().center();
    h.hover_at(button);
    h.run_steps(2);
    h.get_by_label(LABEL).click();
    h.step();
    computed_again(&mut h, &bench, &first);
}

#[test]
fn a_stale_lanes_menu_computes_it_again_and_then_says_it_is_up_to_date() {
    let (bench, mut h, first) = stale_rate();
    let lane = first.output.track;
    open_menu(&mut h, lane);
    assert!(!h.get_by_label(LABEL).accesskit_node().is_disabled());
    choose(&mut h, LABEL);
    computed_again(&mut h, &bench, &first);

    open_menu(&mut h, lane);
    until(&mut h, &bench, |h| {
        h.query_by_label(LABEL).is_some_and(|entry| entry.accesskit_node().is_disabled())
    });
}

/// The session's one operator.
fn reader(bench: &Bench) -> OperatorInfoOwned {
    let served = bench.commands.clone().served();
    let listed = bench.run(async { served.session().analyses().list(&CallContext::local()).await });
    AnalysesByKind::of(listed.expect("listed").into_inner())
        .operators
        .pop()
        .expect("one reads the rate")
}

#[test]
fn a_reader_refused_stays_and_a_toast_and_its_light_say_why() {
    let (bench, mut h, first) = stale_rate();
    let served = bench.commands.clone().served();
    let label = MaxLen::new("counted".to_owned()).expect("a short label");
    let settings = OperatorSettingsOwned { operator: Operator::Channel(Index::new(0)), label: Some(label) };
    bench
        .run(async { served.session().analyses().start(&CallContext::local(), first.output, None, settings.into()).await })
        .expect("begun");
    until(&mut h, &bench, |_| rate(&bench).is_some() && reader(&bench).samples.get() > 0);
    let before = reader(&bench);
    let lane = before.output.track;
    let defaults = AnalysisSettings::default();
    let operator = AnalysisKind { added: AddedRun::Wait, ..defaults.operator };
    let waits = AnalysisSettings { operator, ..defaults };
    bench.commands.use_analysis_settings(waits);
    settle(&mut h);
    assert!(h.query_by_label("Not computed: counted").is_none(), "nothing failed yet");

    open_menu(&mut h, first.output.track);
    choose(&mut h, LABEL);
    until(&mut h, &bench, |h| h.query_by_label("Not computed: counted").is_some());
    let why = "Its computing failed: what it reads has no result yet";
    assert!(h.query_by_label(why).is_some(), "the toast says why");
    until(&mut h, &bench, |h| {
        h.state().panel.lane_state(lane) == Some(&LaneState::Failed { reason: why.to_owned() })
    });
    assert_eq!(reader(&bench).output, before.output, "the result before is the lane's still");
    assert!(h.state().panel.lane_rect(lane).is_some(), "and is drawn");
    until(&mut h, &bench, |_| rate(&bench).is_some());
    settle(&mut h);
    h.snapshot_options("compute_again_refused", &sw_ui_testkit::snapshot_options());

    let light = h.state().panel.lane_light_rect(lane).expect("its light").center();
    h.hover_at(light);
    h.run_steps(35);
    assert!(h.query_all_by_label_contains(why).count() > 1, "the light's card says why too");
    assert!(h.query_by_label(LABEL).is_some(), "still stale: the card offers it again");

    h.get_by_label("Close the notice of counted").click();
    settle(&mut h);
    assert!(h.query_by_label("Not computed: counted").is_none(), "closed");
}

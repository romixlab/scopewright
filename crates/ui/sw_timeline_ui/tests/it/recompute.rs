//! A stale result's lane offers to compute it again (TL-330): in the card of its light and in its menu; off with the
//! reason once it is up to date. One whose new job fails stays, and a toast and its light say why.

use crate::record::Bench;
use crate::spectrogram::{choose, open_menu};
use crate::views::click;
use crate::{HELD_AT_NS, State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::status::LaneState;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{
    Analyses as _, AnalysesByKind, Operator, OperatorInfoOwned, OperatorSettingsOwned, RateInfoOwned, RateSettingsOwned,
};
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{EventsTrack, Tick, TrackHints};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};

/// Against a hang only: a rate of two chunks is counted well under a second.
const WAIT: Duration = Duration::from_secs(10);
/// The entry of the card and of the menu.
const LABEL: &str = "Compute again";

/// The session's one rate, once no job runs.
fn rate(bench: &Bench) -> Option<RateInfoOwned> {
    counted(bench).filter(|(_, ended)| *ended).map(|(rate, _)| rate)
}

/// The session's one rate as it is now, and whether no job runs.
fn counted(bench: &Bench) -> Option<(RateInfoOwned, bool)> {
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    bench.run(async {
        tokio::task::yield_now().await;
        let jobs = served.session().jobs().list(&cx).await.expect("listed");
        let listed = served.session().analyses().list(&cx).await.expect("listed").into_inner();
        let ended = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        AnalysesByKind::of(listed).rates.pop().map(|rate| (rate, ended))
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

/// An event at each of `seconds`, sealed: a rate reads what is sealed.
fn beats(writer: &mut EventsWriter, seconds: &[i64]) {
    for at in seconds {
        let tick = Tick(at * 1_000_000_000);
        writer.push(tick, tick, 0, &[]).expect("written");
    }
    writer.seal().expect("sealed");
}

/// A rate of events, its window 2 s, cancelled before the last event came: its lane is drawn, and says stale.
fn stale_rate() -> (Bench, Harness<'static, State>, RateInfoOwned) {
    let bench = Bench::new();
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    let shape = EventsTrack {
        label: "beats",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    beats(&mut writer, &[0, 1, 2, 3]);
    bench.commands.captures().show(capture.id()).expect("on its track");
    let input = TrackRef { run: capture.id(), track };
    let served = bench.commands.clone().served();
    let cx = CallContext::local();
    let settings = RateSettingsOwned::every(Nanos::new(2_000_000_000), Nanos::new(1_000_000_000));
    let job = bench
        .run(async { served.session().analyses().start(&cx, input, None, settings.into()).await })
        .expect("begun");
    let started = Instant::now();
    while counted(&bench).is_none_or(|(rate, _)| rate.windows.get() == 0) {
        assert!(started.elapsed() < WAIT, "no window came");
    }
    bench.run(async { served.session().jobs().cancel(&cx, job).await }).expect("it runs");
    while rate(&bench).is_none() {
        assert!(started.elapsed() < WAIT, "the cancelled job did not end");
    }
    beats(&mut writer, &[4]);
    drop(writer);
    capture.close().expect("closed");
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
fn a_click_on_a_stale_lanes_light_computes_it_again_as_its_card_says() {
    let (bench, mut h, first) = stale_rate();
    let light = h.state().panel.lane_light_rect(first.output.track).expect("its light").center();
    h.hover_at(light);
    // the card opens after egui's delay, at its place a frame after its first; a frame is 1/60 s
    h.run_steps(35);
    assert!(h.query_by_label_contains(LABEL).is_some(), "the card says what a click does");
    click(&mut h, light);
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
fn a_reader_whose_job_fails_stays_and_a_toast_and_its_light_say_why() {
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
    bench.refuse("sw-operator");
    settle(&mut h);
    assert!(h.query_by_label("Not computed: counted").is_none(), "nothing failed yet");

    open_menu(&mut h, first.output.track);
    choose(&mut h, LABEL);
    until(&mut h, &bench, |h| h.query_by_label("Not computed: counted").is_some());
    let why = "Its computing failed: no task started";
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
    // the card opens after egui's delay of 30 frames, measured first
    h.run_steps(40);
    assert!(h.query_all_by_label_contains(why).count() > 1, "the light's card says why too");
    assert!(h.query_by_label(LABEL).is_some(), "still stale: the card offers it again");

    h.get_by_label("Close the notice of counted").click();
    settle(&mut h);
    assert!(h.query_by_label("Not computed: counted").is_none(), "closed");
}

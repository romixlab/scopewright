//! A result over a span (TL-361) among several recordings of one track, each on its own clock: its head names the span
//! as the ruler reads it, the lane says "not computed" outside it, and the entries of its menu and of that empty part
//! compute it over the whole track or the selection, or show it. While its new result is computed the lane says so.

use crate::comments::drag;
use crate::session::TestSession;
use crate::sound::{RATE, read, read_at};
use crate::spectrogram::{choose, computed_n, open_menu};
use crate::{PERSON, State, SteppingClock, harness, settle};
use egui::{Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_view::status::LaneState;
use std::path::Path;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, SpectrogramInfo, SpectrogramSettings};
use sw_api::sw_session_api::{FileOpened, FilePathOwned, OntoStart, PROJECT_PATH_MAX, Session as _, Spill, Tapes as _};
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::Tick;
use sw_commands::Commands;
use sw_jobs::Known;
use sw_session_host::{Clock as _, HeldTasks};
use sw_sound::TrackSound;
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// 2026-12-17 20:46:00 UTC, ns after the Unix epoch: where the session's time 0 stands.
const EVENING_NS: i64 = 1_797_540_360_000_000_000;
const S: i64 = 1_000_000_000;
/// When the recordings after the first were made, by their own dates: 20 s and 40 s after it.
const MADE: [&str; 2] = ["20:46:20", "20:46:40"];
/// The length of a recording.
const CLIP_SECONDS: u32 = 4;
/// Frames the timeline takes to glide: the theme's glide is well under a second at 60 frames a second.
const GLIDE_FRAMES: usize = 90;

/// Session time `ns`.
fn at(ns: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ns))
}

/// 20:46:21.1 to 20:46:22.36: inside the second recording.
fn inside() -> TimeRange {
    TimeRange::new(at(21_100_000_000), at(22_360_000_000)).expect("a range")
}

/// A tone that rises over a recording.
fn rising() -> Vec<i64> {
    let rate = f64::from(RATE);
    let sample = |k: u32| {
        let t = f64::from(k) / rate;
        (12_000.0 * (std::f64::consts::TAU * (300.0 + 350.0 * t) * t).sin()).round()
    };
    #[expect(clippy::cast_possible_truncation, reason = "within the 16 bits of the clip")]
    (0..RATE * CLIP_SECONDS).map(|k| sample(k) as i64).collect()
}

/// Three recordings of one track in a session dated by them, its spectrograms computed when the test lets them; the
/// track, at the first.
fn recordings(dir: &Path) -> (TestSession, Arc<HeldTasks>, TrackRef) {
    let clock = Arc::new(SteppingClock::on_wall(50 * S, EVENING_NS));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let (commands, tasks) = TestSession::holding(Arc::new(actors), clock, sw_jobs::spectrogram::TASK);
    let clip = Clip { rate: RATE, bytes: 2 };
    let first = dir.join("first.wav");
    clip.wav(&first, &rising()).expect("the clip written");
    read_at(&commands, &first, Nanos::new(0));
    let sound = TrackSound::at(&commands.captures(), Tick(1)).expect("a read").expect("the clip is there");
    let input = TrackRef { run: sound.run(), track: sound.track() };
    for (nth, made) in MADE.into_iter().enumerate() {
        let file = dir.join(format!("later{nth}.wav"));
        clip.bwf(&file, &rising(), ("2026-12-17", made)).expect("the clip written");
        let path = MaxLen::<String, PROJECT_PATH_MAX>::new(file.to_str().expect("text").to_owned()).expect("a short path");
        let served = commands.clone().served();
        let session = served.session();
        let (tapes, cx) = (session.tapes(), CallContext::local());
        let placed = tapes.open_file_onto(&cx, FilePathOwned(path), input, OntoStart::FileTime, Spill::Ask);
        let FileOpened::Sound(opened) = futures_lite::future::block_on(placed).expect("placed") else {
            panic!("a sound, read at once")
        };
        read(&commands, opened.job);
    }
    (commands, tasks, input)
}

/// Runs the spectrograms that wait.
fn compute(tasks: &HeldTasks) {
    while let Some(work) = tasks.take() {
        futures_lite::future::block_on(work);
    }
}

/// The window over [recordings] with a spectrogram over [inside] alone, all three in view.
fn over_a_span(dir: &Path) -> (Harness<'static, State>, TestSession, Arc<HeldTasks>, SpectrogramInfo) {
    let (commands, tasks, input) = recordings(dir);
    let mut h = harness(commands.clone());
    settle(&mut h);
    let served = commands.clone().served();
    let session = served.session();
    let (analyses, cx) = (session.analyses(), CallContext::local());
    let begun = analyses.start_span(&cx, input, inside(), SpectrogramSettings::DEFAULT.into());
    futures_lite::future::block_on(begun).expect("begun over the span");
    compute(&tasks);
    let [found] = computed_n(&mut h, &commands);
    let runs = sw_jobs::runs_over(commands.captures().store(), input.track);
    assert_eq!(runs.len(), 3, "a run for each recording");
    assert_eq!(runs.first(), Some(&input.run), "the oldest first");
    sw_timeline_ui::glide_to_runs(&h.ctx, &runs);
    h.run_steps(GLIDE_FRAMES);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    (h, commands, tasks, found)
}

/// Gives the lane of `track` the span, as a command.
fn set_span(commands: &Commands, track: TrackId, span: Option<TimeRange>) {
    let served = commands.clone().served();
    let session = served.session();
    let (analyses, cx) = (session.analyses(), CallContext::local());
    let begun = analyses.set_span(&cx, track, span);
    futures_lite::future::block_on(begun).expect("begun");
}

/// Hovers the empty part of the lane of `track` between the last two recordings until its card shows.
fn hover_empty(h: &mut Harness<'_, State>, track: TrackId) -> Pos2 {
    let lane = h.state().panel.lane_rect(track).expect("the lane is on screen");
    let empty = pos2(lane.left() + lane.width() * 0.72, lane.center().y);
    h.hover_at(empty);
    h.run_steps(60);
    empty
}

#[test]
fn a_lane_over_a_span_names_it_as_the_ruler_does_and_says_not_computed_outside_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, tasks, found) = over_a_span(dir.path());
    let track = found.output.track;
    let known = Known { spectrograms: vec![found], ..Default::default() };
    let zero = h.state().panel.wall_zero();
    assert_eq!(zero, Some(Tick(EVENING_NS)), "the ruler reads dates");
    let [head] = sw_jobs::heads::of(&known, zero).try_into().expect("one head");
    assert_eq!(head.text, "20:46:21.1, 1.26 s");
    assert!(h.query_by_label(&head.text).is_some(), "the head names the span");
    let empty = h.state().panel.not_computed(track);
    let [before, after] = empty[..] else {
        panic!("before and after the span: {empty:?}")
    };
    let near = |tick: Tick, ns: SessionTime| (tick.0 - ns.raw()).abs() < S / 1_000;
    assert!(near(before.end(), inside().start) && near(after.start(), inside().end), "{empty:?}");
    assert_eq!(h.state().panel.not_recording(track), [], "it says one thing of a stretch");
    hover_empty(&mut h, track);
    assert!(h.query_all_by_label("Not computed").next().is_some(), "the card's title");
    assert!(h.query_by_label("This lane covers only 20:46:21.1, 1.26 s.").is_some(), "why it is empty");
    assert!(h.get_by_label("Compute the selection").accesskit_node().is_disabled(), "nothing is selected");
    h.snapshot_options("span_lane_not_computed", &sw_ui_testkit::snapshot_options());

    choose(&mut h, "Compute the whole track");
    h.run_steps(4);
    assert!(matches!(h.state().panel.lane_state(track), Some(LaneState::Computing { .. })), "the lane says it");
    assert_eq!(h.state().panel.not_computed(track).len(), 0, "the lane covers its whole track from now on");
    compute(&tasks);
    let whole = computed_n::<3>(&mut h, &commands);
    assert!(whole.iter().all(|part| part.span.is_none() && part.output.track == track), "{whole:?}");
    assert!(!matches!(h.state().panel.lane_state(track), Some(LaneState::Computing { .. })), "computed");
    h.hover_at(pos2(1.0, 1.0));
    h.run_steps(30);
    h.snapshot_options("span_lane_whole", &sw_ui_testkit::snapshot_options());
}

/// The span a lane had, given back, undoes the whole track.
#[test]
fn a_lane_given_its_span_back_is_as_it_was() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, tasks, found) = over_a_span(dir.path());
    let track = found.output.track;
    let empty = h.state().panel.not_computed(track);
    set_span(&commands, track, None);
    compute(&tasks);
    let _whole: [SpectrogramInfo; 3] = computed_n(&mut h, &commands);
    set_span(&commands, track, Some(inside()));
    compute(&tasks);
    let [back] = computed_n(&mut h, &commands);
    assert_eq!((back.output.track, back.span), (track, Some(inside())), "the span it had, given back");
    assert_eq!(h.state().panel.not_computed(track), empty);
}

/// Show it zooms to the span with a margin, and Compute the selection takes what is selected.
#[test]
fn a_span_lanes_menu_shows_the_span_and_takes_the_selection() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, tasks, found) = over_a_span(dir.path());
    let track = found.output.track;
    let input = found.input.track;
    let lane = h.state().panel.lane_rect(input).expect("the sound's lane");
    let x = |f: f32| lane.left() + lane.width() * f;
    drag(&mut h, pos2(x(0.88), lane.center().y), pos2(x(0.97), lane.center().y));
    settle(&mut h);
    open_menu(&mut h, track);
    choose(&mut h, "Compute the selection");
    h.run_steps(4);
    compute(&tasks);
    let [selected] = computed_n(&mut h, &commands);
    let span = selected.span.expect("over the selection");
    assert!(inside().end < span.start, "in the third recording: {span:?}");
    assert_eq!(selected.output.track, track, "the same lane");

    open_menu(&mut h, track);
    choose(&mut h, "Show it");
    h.run_steps(GLIDE_FRAMES);
    settle(&mut h);
    let empty = h.state().panel.not_computed(track);
    let lane = h.state().panel.lane_rect(track).expect("the lane");
    h.hover_at(pos2(lane.left() + 60.0, lane.center().y));
    h.run_steps(60);
    assert!(h.query_all_by_label("Not computed").next().is_some(), "a margin before the span: {empty:?}");
    h.hover_at(lane.center());
    h.run_steps(60);
    assert!(h.query_all_by_label("Not computed").next().is_none(), "the span fills the view");
}

/// A lane whose span is far outside the view still says that its new result is computed, and then that it is there.
#[test]
fn a_lane_whose_span_is_out_of_view_says_it_is_computed() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, tasks, found) = over_a_span(dir.path());
    let track = found.output.track;
    let first = sw_jobs::runs_over(commands.captures().store(), found.input.track).first().copied();
    sw_timeline_ui::glide_to_runs(&h.ctx, &[first.expect("three runs")]);
    h.run_steps(GLIDE_FRAMES);
    settle(&mut h);
    let served = commands.clone().served();
    let session = served.session();
    let coarser = SpectrogramSettings { overlap: ww_si::Count::new(2048), ..SpectrogramSettings::DEFAULT };
    let (analyses, cx) = (session.analyses(), CallContext::local());
    let begun = analyses.start(&cx, found.input, Some(found.lane), coarser.into());
    futures_lite::future::block_on(begun).expect("begun with new settings");
    h.run_steps(8);
    assert!(matches!(h.state().panel.lane_state(track), Some(LaneState::Computing { .. })), "its light says so");
    assert!(h.query_all_by_label_contains("computing").next().is_some(), "and its head");
    h.snapshot_options("span_lane_computing_unseen", &sw_ui_testkit::snapshot_options());
    compute(&tasks);
    let [again] = computed_n(&mut h, &commands);
    assert_eq!((again.settings, again.span), (coarser, Some(inside())));
    assert!(!matches!(h.state().panel.lane_state(track), Some(LaneState::Computing { .. })), "done");
}

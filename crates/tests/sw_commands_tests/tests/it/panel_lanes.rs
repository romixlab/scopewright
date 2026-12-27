//! The small lanes of the open panels through the gate (TL-379): listed, changed, and a target shown where it is recorded.

use crate::Bench;
use crate::record::{gaps, of_pw0, record, recorded};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    LookupError, MarkerKind, RoleOwned, RunId, SessionId, SessionTime, SourceRefOwned, TapeRun, TargetOwned, TileNumber, TimeRange,
    TrackId, TrackRef,
};
use sw_capture::Tick;
use sw_capture_api::Capture as _;
use sw_commands::{Commands, PanelLaneLink, SESSION};
use sw_layouts_api::{LayoutError, Layouts as _, PANEL_LANE_SPAN_MAX, PanelLaneLook, PanelLaneOwned, PanelLaneScale};
use sw_session_api::Session as _;
use sw_view_api::{View as _, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};
use ww_uart::Second;

/// A stream of text of the fake Portwright: an item stands at its arrival.
const RECEIVED: &str = "console[0].received";
/// The time between two steps of a test.
const STEP: Duration = Duration::from_millis(5);

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn look(span: Millis<u32>) -> PanelLaneLook {
    PanelLaneLook { span, scale: PanelLaneScale::Fitted }
}

fn moment() -> TargetOwned {
    TargetOwned::Time(SessionTime::new(Nanos::new(5)))
}

/// The lane "Current" of the panel in tile 3, drawn once.
fn drawn(bench: &Bench) -> Arc<PanelLaneLink> {
    drawn_in(&bench.commands, (TileNumber(3), "Current"))
}

/// The lane `name` of the panel in `tile` of the window of `commands`, drawn once.
fn drawn_in(commands: &Commands, (tile, name): (TileNumber, &str)) -> Arc<PanelLaneLink> {
    let link = commands.panel_lane();
    link.tell(PanelLaneOwned {
        tile,
        name: text(name),
        source: SourceRefOwned { role: RoleOwned(text("pw0")), path: text("meter.reading") },
        field: Some(text("current")),
        unit: None,
        look: look(Millis::new(8_000)),
        state: text("live"),
        newest: None,
        extremes: None,
    });
    link
}

/// The lanes `cx` is listed, by tile and name.
async fn listed(bench: &Bench, cx: &CallContext) -> Vec<(u32, String)> {
    let lanes = bench.served.layouts().panel_lanes(cx).await.expect("readable").into_inner();
    lanes.into_iter().map(|lane| (lane.tile.0, lane.name.as_str().to_owned())).collect()
}

/// `millis` of session time in ticks.
fn tick(millis: i64) -> Tick {
    Tick(millis * 1_000_000)
}

/// The stretch of `track` from `start` to `end`.
fn stretch(track: TrackRef, (start, end): (Tick, Tick)) -> TargetOwned {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    TargetOwned::Stretch { track, range: TimeRange { start: at(start), end: at(end) } }
}

/// The one track of the run `tape`.
fn track_of(bench: &Bench, tape: TapeRun) -> TrackRef {
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&tape.run).expect("the run is written");
    let track = run.tracks.keys().next().copied().expect("the stream has a track");
    TrackRef { run: tape.run, track }
}

/// Records [RECEIVED] from now on; one item comes a [STEP] later, and another [STEP] passes.
async fn one_item(bench: &Bench, said: &str) -> TrackRef {
    let tape = record(bench, of_pw0(&[RECEIVED])).await.expect("a tape");
    tokio::time::advance(STEP).await;
    bench.device.consoles()[0].receive(said);
    recorded(bench, tape, 1).await;
    tokio::time::advance(STEP).await;
    track_of(bench, tape)
}

/// The run that has `track` at each of `at`, in milliseconds.
fn runs_at<const N: usize>(commands: &Commands, track: TrackId, at: [i64; N]) -> [Option<RunId>; N] {
    at.map(|at| commands.recorded_at(track, tick(at)).map(|found| found.run))
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_listed_from_its_first_frame_until_its_panel_closes() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::agent();
    let not_drawn = bench.commands.panel_lane();
    let link = drawn(&bench);
    let listed = layouts.panel_lanes(&cx).await.expect("readable").into_inner();
    let [lane] = listed.as_slice() else {
        panic!("one drawn lane: {listed:?}")
    };
    assert_eq!((lane.tile, lane.name.as_str()), (TileNumber(3), "Current"));

    drop((link, not_drawn));
    assert!(layouts.panel_lanes(&cx).await.expect("readable").is_empty(), "the panel closed");
}

#[tokio::test(start_paused = true)]
async fn a_wanted_look_reaches_the_panel_once() {
    let bench = Bench::new();
    let link = drawn(&bench);
    let wanted = look(Millis::new(30_000));
    let (layouts, cx) = (bench.served.layouts(), Bench::person());
    layouts
        .set_panel_lane(&cx, TileNumber(3), text("Current"), wanted)
        .await
        .expect("the lane is there");
    assert_eq!(link.take(), Some(wanted));
    assert_eq!(link.take(), None, "taken");
}

#[tokio::test(start_paused = true)]
async fn a_look_that_cannot_be_is_refused() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let link = drawn(&bench);
    let good = look(PANEL_LANE_SPAN_MAX);

    let other_tile = layouts.set_panel_lane(&cx, TileNumber(4), text("Current"), good).await;
    assert!(matches!(other_tile, Err(CallError::Api(LayoutError::UnknownPanelLane))), "{other_tile:?}");
    let other_name = layouts.set_panel_lane(&cx, TileNumber(3), text("VBUS"), good).await;
    assert!(matches!(other_name, Err(CallError::Api(LayoutError::UnknownPanelLane))), "{other_name:?}");
    let long = look(Millis::new(PANEL_LANE_SPAN_MAX.get() + 1));
    let too_long = layouts.set_panel_lane(&cx, TileNumber(3), text("Current"), long).await;
    assert!(matches!(too_long, Err(CallError::Api(LayoutError::PanelLaneSpan))), "{too_long:?}");
    let nothing = layouts.set_panel_lane(&cx, TileNumber(3), text("Current"), look(Millis::new(0))).await;
    assert!(matches!(&nothing, Err(refused) if !matches!(refused, CallError::Api(_))), "{nothing:?}");
    assert_eq!(link.take(), None, "nothing was wanted");
}

#[tokio::test(start_paused = true)]
async fn a_target_is_shown_for_the_person_and_for_an_agent_they_follow() {
    let bench = Bench::new();
    let (view, agent) = (bench.served.view(), Bench::agent());
    view.show_target(&Bench::person(), moment()).await.expect("shown");
    let refused = view.show_target(&agent, moment()).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    view.follow(&Bench::person(), Bench::agent_id(), true).await.expect("the agent is there");
    view.show_target(&agent, moment()).await.expect("followed");
}

#[tokio::test(start_paused = true)]
async fn lanes_are_listed_by_tile_and_then_as_their_panel_drew_them() {
    let bench = Bench::new();
    let drawn = [(5, "Level"), (3, "VBUS"), (3, "Current")];
    let _links = drawn.map(|(tile, name)| drawn_in(&bench.commands, (TileNumber(tile), name)));
    let expected = [(3, "VBUS"), (3, "Current"), (5, "Level")].map(|(tile, name)| (tile, name.to_owned()));
    assert_eq!(listed(&bench, &Bench::agent()).await, expected);
}

#[tokio::test(start_paused = true)]
async fn a_moment_of_a_running_recording_is_recorded_from_its_first_value_until_now() {
    let bench = Bench::new();
    let track = one_item(&bench, "boot").await;
    let run = Some(track.run);
    // recorded from 0 ms on, the item at 5 ms, and now is 10 ms
    assert_eq!(runs_at(&bench.commands, track.track, [3, 5, 7, 10, 12]), [None, run, run, run, None]);
    assert_eq!(bench.commands.recorded_at(TrackId(1), tick(7)), None, "no such track");

    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    tokio::time::advance(STEP).await;
    assert_eq!(runs_at(&bench.commands, track.track, [3, 7, 14]), [None, run, None], "it stopped at 10 ms");
}

#[tokio::test(start_paused = true)]
async fn a_moment_between_two_recordings_is_not_recorded() {
    let bench = Bench::new();
    let first = one_item(&bench, "first").await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    tokio::time::advance(STEP * 2).await;
    let second = one_item(&bench, "second").await;
    assert_eq!(first.track, second.track, "one stream, one track");
    // the first ran from 0 to 10 ms, the second runs from 20 ms on
    let found = runs_at(&bench.commands, first.track, [7, 15, 27]);
    assert_eq!(found, [Some(first.run), None, Some(second.run)]);
}

#[tokio::test(start_paused = true)]
async fn a_moment_in_a_gap_is_not_recorded() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["uart[0].rx"])).await.expect("a counted stream records");
    let uart = &bench.device.uarts()[0];
    tokio::time::advance(STEP).await;
    uart.receive(Second::micro(100_000_u32), b"ab");
    recorded(&bench, tape, 1).await;
    tokio::time::advance(STEP * 10).await;
    uart.lose(3);
    uart.receive(Second::micro(102_000_u32), b"cd");
    recorded(&bench, tape, 2).await;

    let lost = gaps(&bench, tape);
    let [(from, to)] = lost[0][..] else { panic!("one gap: {lost:?}") };
    let track = track_of(&bench, tape);
    let has = |at| bench.commands.recorded_at(track.track, Tick(at)) == Some(track);
    assert_eq!([from - 1, from, to - 1, to].map(has), [true, false, false, true], "the gap is {from}..{to}");

    let (view, person) = (bench.served.view(), Bench::person());
    let refused = view.show_target(&person, stretch(track, (Tick(from), Tick(to - 1)))).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotRecorded))), "{refused:?}");
    view.show_target(&person, stretch(track, (Tick(from), Tick(to))))
        .await
        .expect("it reaches the next value");
}

#[tokio::test(start_paused = true)]
async fn a_moment_of_a_track_is_shown_only_where_it_is_recorded() {
    let bench = Bench::new();
    let track = one_item(&bench, "boot").await;
    let (view, person) = (bench.served.view(), Bench::person());
    let before = view.get(&person).await.expect("readable");
    for nothing in [(tick(3), tick(3)), (tick(1), tick(4)), (tick(12), tick(20))] {
        let refused = view.show_target(&person, stretch(track, nothing)).await;
        assert!(matches!(refused, Err(CallError::Api(ViewError::NotRecorded))), "{nothing:?}: {refused:?}");
    }
    assert_eq!(view.get(&person).await.expect("readable"), before, "a refused one moves nothing");

    view.show_target(&person, stretch(track, (tick(7), tick(7)))).await.expect("recorded");
    let shown = view.get(&person).await.expect("readable");
    assert_eq!(shown.cursors.playhead, Some(SessionTime::new(Nanos::new(tick(7).0))));
    assert_eq!(shown.selection.tracks.as_slice(), [track]);
    assert_eq!(bench.commands.take_timeline_reveals(), [SESSION], "the timeline comes to the front");
    view.show_target(&person, stretch(track, (tick(3), tick(6)))).await.expect("a value stands in it");
}

#[tokio::test(start_paused = true)]
async fn a_target_that_is_not_there_is_refused_for_what_it_lacks() {
    let bench = Bench::new();
    let track = one_item(&bench, "boot").await;
    let (view, person) = (bench.served.view(), Bench::person());
    let unknown = TrackRef { track: TrackId(1), ..track };
    let refused = view.show_target(&person, stretch(unknown, (tick(7), tick(7)))).await;
    let Err(CallError::Api(ViewError::Lookup { lookup })) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(lookup, LookupError::UnknownTrack);
    let backwards = view.show_target(&person, stretch(track, (tick(7), tick(6)))).await;
    assert!(matches!(&backwards, Err(error) if !matches!(error, CallError::Api(_))), "{backwards:?}");
}

#[tokio::test(start_paused = true)]
async fn a_source_shown_opens_the_view_of_its_device_as_its_link_does() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds([Commands::DEVICE_VIEW.to_owned()]);
    let source = |role: &str| TargetOwned::Source(SourceRefOwned { role: RoleOwned(text(role)), path: text("") });
    let (view, layouts, person) = (bench.served.view(), bench.served.layouts(), Bench::person());
    let refused = view.show_target(&Bench::agent(), source("pw0")).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    let unknown = view.show_target(&person, source("pw7")).await;
    let Err(CallError::Api(ViewError::Lookup { lookup })) = unknown else {
        panic!("{unknown:?}")
    };
    assert_eq!(lookup, LookupError::UnknownSource);
    assert!(layouts.widgets(&person).await.expect("readable").is_empty(), "nothing opened yet");

    view.show_target(&person, source("pw0")).await.expect("pw0 is there");
    let open = layouts.widgets(&person).await.expect("readable").into_inner();
    let kinds: Vec<_> = open.iter().map(|widget| widget.kind.as_str()).collect();
    assert_eq!(kinds, [Commands::DEVICE_VIEW]);
}

/// The person goes to a second project, B; the agent stays in the first. B's id.
async fn second_project(bench: &Bench) -> SessionId {
    let person = Bench::person();
    // the first holds something, so it stays open
    bench.served.view().mark(&person, moment(), text("in A"), MarkerKind::Note).await.expect("put");
    bench.served.session().new(&person, text("bench B")).await.expect("room for one more")
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_of_the_project_its_window_shows() {
    let bench = Bench::new();
    let window = bench.commands.window().expect("room for a window");
    let link = drawn_in(window.commands(), (TileNumber(3), "Current"));
    let b = second_project(&bench).await;
    let (in_a, in_b) = (Bench::agent(), Bench::person());
    let here = [(3, "Current".to_owned())];
    assert_eq!(listed(&bench, &in_a).await, here);
    assert!(listed(&bench, &in_b).await.is_empty(), "the window shows the first project");

    let (layouts, wanted) = (bench.served.layouts(), look(Millis::new(30_000)));
    let refused = layouts.set_panel_lane(&in_b, TileNumber(3), text("Current"), wanted).await;
    assert!(matches!(refused, Err(CallError::Api(LayoutError::UnknownPanelLane))), "{refused:?}");
    assert_eq!(link.take(), None, "a command of the other project changes nothing");
    layouts
        .set_panel_lane(&in_a, TileNumber(3), text("Current"), wanted)
        .await
        .expect("the lane is there");
    assert_eq!(link.take(), Some(wanted));

    let of_window = CallContext::local().with_connection(window.connection());
    bench.served.session().attach(&of_window, b).await.expect("it is open");
    assert!(listed(&bench, &in_a).await.is_empty(), "the window went to the other project");
    assert_eq!(listed(&bench, &in_b).await, here);
}

#[tokio::test(start_paused = true)]
async fn a_moment_is_looked_up_in_the_project_the_window_shows() {
    let bench = Bench::new();
    let window = bench.commands.window().expect("room for a window");
    let track = one_item(&bench, "boot").await;
    second_project(&bench).await;
    assert_eq!(window.commands().recorded_at(track.track, tick(7)), Some(track));
    assert_eq!(bench.commands.recorded_at(track.track, tick(7)), None, "the other project recorded nothing");
}

//! The timeline and the session's shared view (AI-28): it goes where a link, the palette or an agent moves the view, and
//! the view tells where the person moves the timeline.

use crate::record::Bench;
use crate::{Page, State, harness, harness_stepped, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ww_si::{Count, Fixed, Millis, Nanos};
use sw_api::sw_api_types::{ItemRef, SelectionOwned, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef, ViewStateOwned};
use sw_api::sw_capture_api::Capture as _;
use sw_api::sw_session_api::{SESSION_NAME_MAX, Session as _};
use sw_api::sw_view_api::{LinkId, View as _, ViewMove};
use sw_areas_ui::comment::followed;
use sw_timeline_ui::{Puck, TimelinePanel, give_puck};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Steps in which a glide ends and the calls of both ways are answered.
const REST_STEPS: usize = 90;

/// A window too low for three lanes.
const LOW: [f32; 2] = [900.0, 200.0];

/// A timeline at rest over one recorded track.
fn recorded() -> (Bench, Harness<'static, State>, TrackRef) {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let run = bench.record(&["plug.current"]);
    bench.send(run, 1_000_000_000, |pw0| pw0.plug().measure(Fixed::new(250)));
    let served = bench.commands.clone().served();
    bench.run(served.capture().stop(&CallContext::local(), None)).expect("stopped");
    settle(&mut h);
    h.run_steps(REST_STEPS);
    let track: TrackId = *bench.tracks(run).0.first().expect("a lane per stream");
    (bench, h, TrackRef { run, track })
}

fn range(start: i64, end: i64) -> TimeRange {
    let at = |ns| SessionTime::new(Nanos::new(ns));
    TimeRange::new(at(start), at(end)).expect("in order")
}

/// What the shared view holds.
fn view(bench: &Bench) -> ViewStateOwned {
    bench.run(bench.commands.clone().served().view().get(&CallContext::local())).expect("readable")
}

/// Shows `range` in the shared view and lets the timeline take it.
fn show(bench: &Bench, h: &mut Harness<'_, State>, range: TimeRange) {
    bench
        .run(bench.commands.clone().served().view().show(&CallContext::local(), range, None))
        .expect("shown");
    h.run_steps(REST_STEPS);
}

/// Makes link 1 of the session, to `target`.
fn link(bench: &Bench, target: TargetOwned) {
    let name = MaxLen::new("the dip".to_owned()).expect("short");
    let served = bench.commands.clone().served();
    bench.run(served.view().link(&CallContext::local(), target, name)).expect("it is there");
}

/// Follows link 1, as a click on its chip does, and lets the timeline take it.
fn follow_link(bench: &Bench, h: &mut Harness<'_, State>) {
    let served = bench.commands.clone().served();
    bench.run(served.view().show_link(&CallContext::local(), LinkId(1))).expect("shown");
    h.run_steps(REST_STEPS);
}

/// The middle of the timeline's window and its length, in seconds of the session.
fn window(h: &Harness<'_, State>) -> (f64, f64) {
    let window = h.state().panel.window().expect("drawn");
    #[expect(clippy::cast_precision_loss, reason = "a time of seconds")]
    let anchor = window.anchor().tick.0 as f64 / 1e9;
    (anchor + window.center().get(), window.span().get())
}

#[test]
fn the_timeline_goes_where_the_shared_view_is_moved_and_stays() {
    let (bench, mut h, _) = recorded();
    let asked = range(400_000_000, 600_000_000);
    show(&bench, &mut h, asked);
    let (middle, length) = window(&h);
    assert!((middle - 0.5).abs() < 0.01, "the range is in the middle: {middle}");
    assert!((0.2..0.3).contains(&length), "it fills the window: {length}");
    assert_eq!(view(&bench).visible.range, asked, "what was asked is not overwritten");
    h.run_steps(REST_STEPS);
    assert_eq!(window(&h), (middle, length), "nothing moves it on");
}

#[test]
fn a_range_shown_again_brings_the_timeline_back_after_the_person_moved_it() {
    let (bench, mut h, _) = recorded();
    let asked = range(400_000_000, 600_000_000);
    show(&bench, &mut h, asked);
    give_puck(&h.ctx, Puck { pan_px_per_s: egui::vec2(-6_000.0, 0.0), zoom_per_s: 0.0 });
    h.run_steps(REST_STEPS);
    let moved = window(&h).0;
    assert!((moved - 0.5).abs() > 0.02, "the person moved it: {moved}");
    assert_ne!(view(&bench).visible.range, asked, "the view tells where the person is");

    show(&bench, &mut h, asked);
    assert!((window(&h).0 - 0.5).abs() < 0.01, "back at the range: {:?}", window(&h));
}

/// A comment on an area proposes the time from it: the shared view hears nothing while the timeline follows (TL-364).
#[test]
fn a_timeline_that_follows_a_recording_tells_where_it_stands() {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let session = bench.commands.focused();
    assert_eq!(followed(&h.ctx, session), None, "at rest the shared view knows");
    let run = bench.record(&["plug.current"]);
    bench.send(run, 60_000_000_000, |pw0| pw0.plug().measure(Fixed::new(250)));
    h.run_steps(REST_STEPS);
    let now = followed(&h.ctx, session).expect("it follows").visible;
    #[expect(clippy::cast_precision_loss, reason = "a time of seconds")]
    let middle = (now.start.raw() + now.end.raw()) as f64 / 2e9;
    assert!((middle - window(&h).0).abs() < 0.01, "the window on screen: {middle}");
    assert_ne!(view(&bench).visible.range, now, "the shared view is still where the timeline was before");

    let served = bench.commands.clone().served();
    bench.run(served.capture().stop(&CallContext::local(), None)).expect("stopped");
    settle(&mut h);
    h.run_steps(REST_STEPS);
    assert_eq!(followed(&h.ctx, session), None);
}

/// On another page, or in a window on another workspace, only the timeline's logic runs: what an agent asks of it there
/// still counts, and reaches the views linked to it in other windows.
#[test]
fn a_hidden_timeline_goes_where_the_shared_view_is_moved() {
    let (bench, mut h, track) = recorded();
    let commands = &bench.commands;
    let context = sw_linked_ui::view_context(&h.ctx, commands.captures().clock().key());
    h.state_mut().page = Page::Away;
    h.run_steps(REST_STEPS);
    let selected = range(200_000_000, 700_000_000);
    let selection = SelectionOwned {
        items: MaxLen::new(Vec::new()).expect("empty"),
        range: Some(selected),
        tracks: MaxLen::new(vec![track]).expect("one"),
    };
    let served = commands.clone().served();
    bench.run(served.view().select(&CallContext::local(), selection.clone())).expect("selected");
    h.run_steps(REST_STEPS);
    let shared = context.get().1.selection.range().map(|span| (span.start().0, span.end().0));
    assert_eq!(shared, Some((200_000_000, 700_000_000)), "the linked views show the selection");
    assert_eq!(view(&bench).selection, selection, "it is not sent back changed");

    let asked = range(400_000_000, 600_000_000);
    show(&bench, &mut h, asked);
    assert!((window(&h).0 - 0.5).abs() < 0.01, "the range is in the middle: {:?}", window(&h));
    assert_eq!(view(&bench).visible.range, asked, "what was asked is not overwritten");
    h.state_mut().page = Page::Whole;
    h.run_steps(REST_STEPS);
    assert!((window(&h).0 - 0.5).abs() < 0.01, "it stays there once drawn: {:?}", window(&h));
}

/// Opens another project and comes back to the one of the bench before a frame is drawn, as where a start tab closes: the
/// timeline goes on with a view made anew.
fn to_another_project_and_back(bench: &Bench, h: &mut Harness<'_, State>) {
    let (own, served) = (bench.commands.focused(), bench.commands.clone().served());
    let name = MaxLen::<String, SESSION_NAME_MAX>::new("bench B".to_owned()).expect("short");
    bench.run(served.session().new(&CallContext::local(), name)).expect("room for one more");
    bench.run(served.session().attach(&CallContext::local(), own)).expect("it is open");
    h.run_steps(REST_STEPS);
}

/// An agent works while the person types in another program: the window has no focus, and its timeline follows all the same.
#[test]
fn a_timeline_made_anew_in_a_window_without_the_focus_goes_where_the_view_is_moved() {
    let (bench, mut h, _) = recorded();
    h.input_mut().focused = false;
    to_another_project_and_back(&bench, &mut h);

    let asked = range(400_000_000, 600_000_000);
    show(&bench, &mut h, asked);
    assert!((window(&h).0 - 0.5).abs() < 0.01, "view.show moves it: {:?}", window(&h));

    let served = bench.commands.clone().served();
    let glided = bench.run(served.view().glide(&CallContext::local(), range(100_000_000, 300_000_000), Millis::new(100)));
    assert_eq!(glided.expect("asked"), ViewMove::Goes);
    h.run_steps(REST_STEPS);
    assert!((window(&h).0 - 0.2).abs() < 0.01, "view.glide moves it: {:?}", window(&h));
}

#[test]
fn a_hidden_timeline_made_anew_goes_where_the_view_is_moved() {
    let (bench, mut h, _) = recorded();
    h.state_mut().page = Page::Away;
    to_another_project_and_back(&bench, &mut h);
    show(&bench, &mut h, range(400_000_000, 600_000_000));
    assert!((window(&h).0 - 0.5).abs() < 0.01, "{:?}", window(&h));
}

/// The view keeps the range while the timeline follows the live edge, so the second call changes nothing in it.
#[test]
fn a_range_shown_again_lets_go_of_the_live_edge() {
    let (bench, mut h, _) = recorded();
    let asked = range(400_000_000, 600_000_000);
    show(&bench, &mut h, asked);
    h.get_by_label(eventfull_timeline::ruler::FOLLOW_LABEL).click();
    h.run_steps(REST_STEPS);
    assert!(h.state().panel.follows(), "the click turned follow on");

    show(&bench, &mut h, asked);
    assert!(!h.state().panel.follows(), "it lets go of the live edge");
    assert!((window(&h).0 - 0.5).abs() < 0.01, "back at the range: {:?}", window(&h));
}

#[test]
fn the_answer_of_a_move_says_whether_a_timeline_goes_there() {
    let (bench, h, _) = recorded();
    let served = bench.commands.clone().served();
    let shown = || bench.run(served.view().show(&CallContext::local(), range(0, 500_000_000), None)).expect("shown");
    assert_eq!(shown(), ViewMove::Goes);
    drop(h);
    assert_eq!(shown(), ViewMove::NoTimeline, "its timeline closed");
}

/// Whether the lane of `track` is whole on screen.
fn is_on_screen(h: &Harness<'_, State>, track: TrackId) -> bool {
    let panel = &h.state().panel;
    let area = panel.lanes_rect().expect("drawn");
    panel
        .lane_rect(track)
        .is_some_and(|lane| area.top() <= lane.top() && lane.bottom() <= area.bottom())
}

#[test]
fn a_track_shown_in_the_shared_view_comes_on_screen() {
    let bench = Bench::new();
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (LOW, 1.0 / 60.0));
    settle(&mut h);
    let run = bench.record(&["plug.current", "plug.port", "console[0].received"]);
    bench.send(run, 1_000_000_000, |pw0| pw0.plug().measure(Fixed::new(250)));
    let served = bench.commands.clone().served();
    bench.run(served.capture().stop(&CallContext::local(), None)).expect("stopped");
    settle(&mut h);
    h.run_steps(REST_STEPS);

    let bottom = |track: &TrackId| h.state().panel.lane_rect(*track).map_or(f32::INFINITY, |lane| lane.bottom());
    let (tracks, _) = bench.tracks(run);
    let last = tracks.into_iter().max_by(|a, b| bottom(a).total_cmp(&bottom(b))).expect("a lane per stream");
    assert!(!is_on_screen(&h, last), "it starts below the view");

    let lanes = MaxLen::new(vec![TrackRef { run, track: last }]).expect("one");
    bench
        .run(served.view().show(&CallContext::local(), range(0, 2_000_000_000), Some(lanes)))
        .expect("shown");
    h.run_steps(REST_STEPS);
    assert!(
        is_on_screen(&h, last),
        "{:?} in {:?}",
        h.state().panel.lane_rect(last),
        h.state().panel.lanes_rect()
    );
}

/// A chip that scrolled away or whose tile closed draws no pass that could take its mark back.
#[test]
fn the_mark_of_a_chip_that_is_gone_goes_with_the_next_frames() {
    let (bench, mut h, track) = recorded();
    let first = ItemRef { run: track.run, track: track.track, ordinal: 0 };
    let target = TargetOwned::Items { first, count: Count::new(1) };
    link(&bench, target.clone());
    let commands = &bench.commands;
    let context = sw_linked_ui::view_context(&h.ctx, commands.captures().clock().key());
    sw_timeline_ui::point_at(&h.ctx, commands, (commands.focused(), &target));
    let lit = context.get().1;
    assert_eq!(lit.hover.map(|hover| hover.item), Some(first), "lit while the pointer is on the chip");
    assert!(lit.skim.is_some() && lit.highlight.is_some());

    h.run_steps(4);
    let dark = context.get().1;
    assert_eq!((dark.hover, dark.skim, dark.highlight), (None, None, None));
}

/// The view keeps the range of the link while the timeline follows the live edge, so the second click changed nothing in it.
#[test]
fn a_link_followed_again_lets_go_of_the_live_edge() {
    let (bench, mut h, _) = recorded();
    let asked = range(400_000_000, 600_000_000);
    link(&bench, TargetOwned::Range(asked));
    follow_link(&bench, &mut h);
    assert!((window(&h).0 - 0.5).abs() < 0.01, "at the range: {:?}", window(&h));

    h.get_by_label(eventfull_timeline::ruler::FOLLOW_LABEL).click();
    h.run_steps(REST_STEPS);
    assert!(h.state().panel.follows(), "the click turned follow on");
    assert_eq!(view(&bench).visible.range, asked, "a timeline that follows tells no place of its own");

    follow_link(&bench, &mut h);
    assert!(!h.state().panel.follows(), "the link lets go of the live edge");
    assert!((window(&h).0 - 0.5).abs() < 0.01, "back at the range: {:?}", window(&h));
}

#[test]
fn a_selection_of_the_shared_view_is_the_timelines() {
    let (bench, mut h, track) = recorded();
    let selection = SelectionOwned {
        items: MaxLen::new(Vec::new()).expect("empty"),
        range: Some(range(200_000_000, 700_000_000)),
        tracks: MaxLen::new(vec![track]).expect("one"),
    };
    let served = bench.commands.clone().served();
    bench.run(served.view().select(&CallContext::local(), selection.clone())).expect("selected");
    h.run_steps(REST_STEPS);
    assert_eq!(view(&bench).selection, selection, "it is not sent back changed");

    // a click on the lane drops the selection in the timeline, and so in the view
    let lane = h.state().panel.lane_rect(track.track).expect("the lane is on screen");
    crate::runs::click_at(&mut h, (crate::runs::first, track.track), lane.center().x);
    h.run_steps(REST_STEPS);
    assert_eq!(view(&bench).selection.range, None, "the view tells what the person selects");
}

/// Makes link 1 of the session, to `ns` of it.
fn link_to_moment(bench: &Bench, ns: i64) {
    link(bench, TargetOwned::Time(SessionTime::new(Nanos::new(ns))));
}

/// Where the timeline's playhead stands, nanoseconds of the session.
fn playhead(h: &Harness<'_, State>) -> Option<i64> {
    h.state().panel.cursor().map(|tick| tick.0)
}

#[test]
fn a_link_to_a_moment_moves_the_playhead_there_each_time() {
    let (bench, mut h, _) = recorded();
    link_to_moment(&bench, 500_000_000);
    follow_link(&bench, &mut h);
    assert_eq!(playhead(&h), Some(500_000_000));
    assert!((window(&h).0 - 0.5).abs() < 0.01, "in the middle: {:?}", window(&h));

    let moved = crate::transport::put_playhead(&mut h);
    h.run_steps(REST_STEPS);
    assert_ne!(moved, 500_000_000, "the person puts it elsewhere");
    assert_eq!(playhead(&h), Some(moved), "and there it stays");
    let shared = view(&bench).cursors.playhead.map(|at| at.raw());
    assert_eq!(shared, Some(moved), "the view tells it");

    follow_link(&bench, &mut h);
    assert_eq!(playhead(&h), Some(500_000_000), "back by a second click");
}

#[test]
fn a_hidden_timeline_moves_its_playhead_for_a_link() {
    let (bench, mut h, _) = recorded();
    link_to_moment(&bench, 500_000_000);
    h.state_mut().page = Page::Away;
    h.run_steps(REST_STEPS);
    follow_link(&bench, &mut h);
    assert_eq!(playhead(&h), Some(500_000_000));
    h.state_mut().page = Page::Whole;
    h.run_steps(REST_STEPS);
    assert_eq!(playhead(&h), Some(500_000_000), "it stays there once drawn");
}

#[test]
fn the_target_of_a_followed_link_is_lit_for_a_moment() {
    let (bench, mut h, track) = recorded();
    let target = TargetOwned::Item(ItemRef { run: track.run, track: track.track, ordinal: 0 });
    link(&bench, target.clone());
    let commands = bench.commands.clone();
    let served = commands.clone().served();
    bench.run(served.view().show_link(&CallContext::local(), LinkId(1))).expect("shown");
    let is_lit = |h: &Harness<'_, State>| sw_timeline_ui::is_pointed(&h.ctx, &commands, (commands.focused(), &target));
    h.run_steps(20);
    assert!(is_lit(&h), "without the pointer on its chip");
    let start = h.ctx.input(|input| input.time);
    while is_lit(&h) {
        h.step();
        let lit = h.ctx.input(|input| input.time) - start;
        assert!(lit < 5.0, "the light goes out");
    }
}

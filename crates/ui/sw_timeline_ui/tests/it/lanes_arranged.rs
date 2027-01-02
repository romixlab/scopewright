//! Commands order, size, hide and pin the lanes of a timeline that is open, also those of a logic recording (TL-389).

use crate::logic_rows::bank;
use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::{State, harness_of, settle};
use egui_kittest::Harness;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{LanePlace, LanePoints, Lanes as _, Session as _};
use sw_api_types::TrackId;
use sw_capture::{Capture, EventsTrack, Tick, TickSpan, TrackHints};
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The tracks are shown over this, on the session's clock.
const SECOND_NS: i64 = 1_000_000_000;

fn text(capture: &mut Capture, label: &str) -> TrackId {
    let shape = EventsTrack {
        label,
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut items) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    items.push(Tick(0), Tick(0), 0, &[]).expect("written");
    track
}

/// A window with the lanes `a` and `b` and a logic recording, its session and their tracks.
fn window() -> (Harness<'static, State>, TestSession, [TrackId; 3]) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let captures = commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let tracks = [
        text(&mut capture, "a"),
        text(&mut capture, "b"),
        bank(&mut capture, 0, ["CLK", "RX"]),
    ];
    let run = capture.id();
    capture.close().expect("closed");
    let span = TickSpan::new(Tick(0), Tick(SECOND_NS)).expect("in order");
    captures.show_over(run, &tracks, (captures.clock().key(), span)).expect("shown");
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    drawn(&mut h);
    (h, commands, tracks)
}

/// Draws until the lanes stand.
fn drawn(h: &mut Harness<'_, State>) {
    settle(h);
    h.run_steps(30);
    assert_eq!(h.state().panel.error(), None);
}

fn place(h: &mut Harness<'_, State>, commands: &TestSession, tracks: &[TrackId], at: LanePlace) {
    let served = commands.clone().served();
    let tracks = MaxLen::new(tracks.to_vec()).expect("a few");
    futures_lite::future::block_on(served.session().lanes().place(&CallContext::local(), tracks, at)).expect("placed");
    drawn(h);
}

/// The lanes of `tracks` that are on screen, from the top.
fn from_top(h: &Harness<'_, State>, tracks: [TrackId; 3]) -> Vec<TrackId> {
    let top = |track: TrackId| h.state().panel.head_rect(track).map(|head| (head.top(), track));
    let mut heads: Vec<(f32, TrackId)> = tracks.into_iter().filter_map(top).collect();
    heads.sort_by(|a, b| a.0.total_cmp(&b.0));
    heads.into_iter().map(|(_, track)| track).collect()
}

#[test]
fn lanes_and_a_logic_recording_go_where_a_command_puts_them() {
    let (mut h, commands, tracks) = window();
    let [a, b, logic] = tracks;
    for wanted in [[a, logic, b], [b, a, logic], [logic, b, a], [a, b, logic]] {
        place(&mut h, &commands, &wanted, LanePlace::First);
        assert_eq!(from_top(&h, tracks), wanted);
    }
    place(&mut h, &commands, &[b], LanePlace::After { track: logic });
    assert_eq!(from_top(&h, tracks), [a, logic, b], "a lane goes under the logic recording");

    let mut again = harness_of(commands.clone(), TimelinePanel::default());
    drawn(&mut again);
    assert_eq!(from_top(&again, tracks), [a, logic, b], "the project keeps the order");
}

#[test]
fn a_command_sizes_and_hides_lanes_of_an_open_timeline() {
    let (mut h, commands, tracks) = window();
    let [_, b, logic] = tracks;
    let served = commands.clone().served();
    let (person, session) = (CallContext::local(), served.session());
    for track in [b, logic] {
        let height = |h: &Harness<'_, State>| h.state().panel.lane_rect(track).map(|lane| lane.height());
        let before = height(&h).expect("on screen");
        futures_lite::future::block_on(session.lanes().size(&person, track, Some(LanePoints(150)))).expect("sized");
        drawn(&mut h);
        let after = height(&h).expect("on screen");
        assert!((after - 150.0).abs() < 2.0, "150 points, not {after}; it was {before}");

        futures_lite::future::block_on(session.lanes().show(&person, track, false)).expect("hidden");
        drawn(&mut h);
        assert!(!from_top(&h, tracks).contains(&track), "hidden");
        futures_lite::future::block_on(session.lanes().show(&person, track, true)).expect("shown");
        drawn(&mut h);
        assert_eq!(height(&h), Some(after), "back, as high as it was");
        futures_lite::future::block_on(session.lanes().size(&person, track, None)).expect("sized");
        drawn(&mut h);
        assert_eq!(height(&h), Some(before), "its own size again");
    }
}

#[test]
fn a_pinned_logic_recording_stands_before_the_lanes() {
    let (mut h, commands, tracks) = window();
    let [a, b, logic] = tracks;
    place(&mut h, &commands, &[a, b, logic], LanePlace::First);
    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().lanes().pin(&CallContext::local(), logic, true)).expect("pinned");
    drawn(&mut h);
    assert_eq!(from_top(&h, tracks), [logic, a, b]);
}

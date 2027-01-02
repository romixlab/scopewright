//! The lanes of the timeline ordered, sized, hidden and pinned through the gate (TL-389).

use crate::Bench;
use crate::saved_levels::stored;
use std::num::NonZeroU16;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, TrackId};
use sw_capture::eventfull_store::BankOptions;
use sw_capture::{Capture, EventsTrack, Tick, Ticks, TrackHints};
use sw_lane_split::{LaneEdit, PlaceAt, Points};
use sw_session_api::{
    ArrangedKind, ArrangedLaneOwned, LANE_SIZE_MAX, LANE_SIZE_MIN, LanePlace, LanePoints, Lanes as _, Session as _, SessionError,
};
use sw_track_defs::{BankSignalShape, BankTrack};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_tape::bank::SignalLevels;

/// Adds a track of texts named `label`.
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

/// Adds a bank of a signal named `label`, in the scopes `scope`.
fn bank(capture: &mut Capture, label: &str, scope: &[&str]) -> TrackId {
    let signal = BankSignalShape {
        scope,
        name: "CLK",
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack { label, dimensions: &[], signals: &[signal], early: Ticks(1_000) };
    let (track, mut bank) = capture.add_bank(&shape, (Tick(0), BankOptions::default()), TrackHints::default()).expect("a track");
    bank.push_word(0, Tick(0), 1).expect("in order");
    bank.advance(Tick(1_000)).expect("in order");
    track
}

/// A bench with the tracks that `add` makes, a run each.
fn bench_of<const N: usize>(add: [&dyn Fn(&mut Capture) -> TrackId; N]) -> (Bench, [TrackId; N]) {
    let bench = Bench::new();
    let captures = bench.commands.captures();
    let mut nonce = 0;
    let tracks = add.map(|add| {
        nonce += 1;
        let mut track = None;
        stored(&captures, nonce, |capture| *track.insert(add(capture)));
        track.expect("added")
    });
    (bench, tracks)
}

/// A bench with the lanes `a`, `b` and `c`, and a bank of one lane.
fn with_lanes() -> (Bench, [TrackId; 4]) {
    bench_of([&|c| text(c, "a"), &|c| text(c, "b"), &|c| text(c, "c"), &|c| bank(c, "logic", &[])])
}

async fn list(bench: &Bench) -> Vec<ArrangedLaneOwned> {
    let listed = bench.served.session().lanes().list(&Bench::agent()).await.expect("read");
    assert_eq!(listed.left_out.get(), 0);
    listed.lanes.to_vec()
}

async fn order(bench: &Bench) -> Vec<TrackId> {
    list(bench).await.iter().map(|lane| lane.track).collect()
}

async fn place(bench: &Bench, tracks: &[TrackId], at: LanePlace) -> Result<(), CallError<SessionError>> {
    let tracks = MaxLen::new(tracks.to_vec()).expect("a few");
    bench.served.session().lanes().place(&Bench::person(), tracks, at).await
}

async fn lane(bench: &Bench, track: TrackId) -> ArrangedLaneOwned {
    list(bench).await.into_iter().find(|lane| lane.track == track).expect("listed")
}

#[tokio::test(start_paused = true)]
async fn lanes_go_where_they_are_put_and_the_earlier_order_comes_back() {
    let (bench, [a, b, c, logic]) = with_lanes();
    bench.agent_to_front().await;
    let before = order(&bench).await;
    assert_eq!(before, [logic, a, b, c], "as a new project opens");

    place(&bench, &[c, a], LanePlace::First).await.expect("placed");
    assert_eq!(order(&bench).await, [c, a, logic, b]);
    place(&bench, &[c], LanePlace::Last).await.expect("placed");
    assert_eq!(order(&bench).await, [a, logic, b, c]);
    place(&bench, &[c], LanePlace::Before { track: b }).await.expect("placed");
    assert_eq!(order(&bench).await, [a, logic, c, b]);
    place(&bench, &before, LanePlace::First).await.expect("placed");
    assert_eq!(order(&bench).await, before, "all lanes given put the order back");
}

#[tokio::test(start_paused = true)]
async fn a_logic_recording_goes_among_the_other_lanes() {
    let (bench, [a, b, c, logic]) = with_lanes();
    bench.agent_to_front().await;
    assert_eq!(lane(&bench, logic).await.kind, ArrangedKind::Logic);
    place(&bench, &[logic], LanePlace::After { track: b }).await.expect("placed");
    assert_eq!(order(&bench).await, [a, b, logic, c]);
    place(&bench, &[a], LanePlace::After { track: logic }).await.expect("placed");
    assert_eq!(order(&bench).await, [b, logic, a, c], "a lane goes next to it too");
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_sized_hidden_and_pinned_and_set_back() {
    let (bench, [a, b, _, logic]) = with_lanes();
    bench.agent_to_front().await;
    let (person, session) = (Bench::person(), bench.served.session());
    let lanes = session.lanes();
    for track in [b, logic] {
        let before = lane(&bench, track).await;
        assert_eq!((before.size, before.shows, before.pinned), (None, true, false));
        lanes.size(&person, track, Some(LanePoints(120))).await.expect("sized");
        lanes.show(&person, track, false).await.expect("hidden");
        lanes.pin(&person, track, true).await.expect("pinned");
        let set = lane(&bench, track).await;
        assert_eq!((set.size, set.shows, set.pinned), (Some(LanePoints(120)), false, true));
        assert_eq!(order(&bench).await[0], track, "the pinned one is before the others");
        lanes.size(&person, track, None).await.expect("sized");
        lanes.show(&person, track, true).await.expect("shown");
        lanes.pin(&person, track, false).await.expect("let go");
        assert_eq!(lane(&bench, track).await, before);
    }
    lanes.pin(&person, b, true).await.expect("pinned");
    place(&bench, &[a], LanePlace::After { track: b }).await.expect("placed");
    assert!(lane(&bench, a).await.pinned, "next to a pinned lane it is pinned");
}

#[tokio::test(start_paused = true)]
async fn an_open_timeline_is_told_each_edit_once() {
    let (bench, [a, b, ..]) = with_lanes();
    let (person, session) = (Bench::person(), bench.served.session());
    let seen = bench.commands.lanes_arranged();
    place(&bench, &[b], LanePlace::Before { track: a }).await.expect("placed");
    session.lanes().size(&person, a, Some(LanePoints(40))).await.expect("sized");
    let (now, edits) = bench.commands.arranged_since(seen);
    let placed = LaneEdit::Place { tracks: vec![b], at: PlaceAt::Before(a) };
    assert_eq!(edits, [placed, LaneEdit::Size { track: a, size: Some(Points(40)) }]);
    assert_eq!(bench.commands.arranged_since(now), (now, Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_arranged_is_refused_and_changes_nothing() {
    let (bench, [a, signals]) = bench_of([&|c| text(c, "a"), &|c| bank(c, "chip", &["top"])]);
    bench.agent_to_front().await;
    let (person, session) = (Bench::person(), bench.served.session());
    let lanes = session.lanes();
    assert_eq!(lane(&bench, signals).await.kind, ArrangedKind::Signals);
    let before = bench.commands.lanes_arranged();

    let unknown = place(&bench, &[TrackId(1)], LanePlace::First).await;
    let is_unknown = matches!(unknown, Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack })));
    assert!(is_unknown, "{unknown:?}");
    for (tracks, at) in [
        (vec![], LanePlace::First),
        (vec![a, a], LanePlace::First),
        (vec![a], LanePlace::Before { track: a }),
        (vec![signals], LanePlace::First),
        (vec![a], LanePlace::After { track: signals }),
    ] {
        let refused = place(&bench, &tracks, at).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "{tracks:?} {at:?}: {refused:?}");
    }
    for size in [LanePoints(LANE_SIZE_MIN.0 - 1), LanePoints(LANE_SIZE_MAX.0 + 1)] {
        lanes.size(&person, a, Some(size)).await.expect_err("out of the limits");
    }
    assert_eq!(bench.commands.lanes_arranged(), before, "no timeline is told");
    assert_eq!(bench.commands.view_layout(), None, "nothing is kept");
}

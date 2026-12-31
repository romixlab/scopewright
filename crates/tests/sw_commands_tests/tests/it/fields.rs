//! `session.fields` (TL-383): a field of a track is shown in a lane, over another of its unit, or on an axis of an XY view.
//! Each change is one step of undo, and one that cannot be is refused and changes nothing.

use crate::Bench;
use crate::made::samples::tones;
use crate::own_types::recorded;
use crate::record::{of_pw0, record};
use sw_api::Scopewright as _;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, EntryRef, FieldRefOwned, LookupError, SeriesChannel, TrackId, TrackPair};
use sw_session_api::{FieldPlaceOwned, FieldShows, FieldViewsOwned, Fields as _, History as _, Session as _, SessionError, XyAxis};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

fn field(track: TrackId, path: &str) -> FieldRefOwned {
    FieldRefOwned::Track { track, path: MaxLen::new(path.to_owned()).expect("short") }
}

async fn show(bench: &Bench, field: FieldRefOwned, place: FieldPlaceOwned) -> Result<EntryRef, CallError<SessionError>> {
    bench.served.session().fields().show(&Bench::person(), field, place).await
}

async fn views(bench: &Bench) -> FieldViewsOwned {
    bench.served.session().fields().list(&Bench::person()).await.expect("read")
}

/// The fields of each lane.
async fn lanes(bench: &Bench) -> Vec<Vec<FieldRefOwned>> {
    views(bench).await.lanes.iter().map(|lane| lane.fields.to_vec()).collect()
}

async fn undo(bench: &Bench) {
    bench.served.session().history().undo(&Bench::person()).await.expect("one step");
}

fn refused<T: std::fmt::Debug>(answer: Result<T, CallError<SessionError>>) -> SessionError {
    match answer {
        Err(CallError::Api(error)) => error,
        other => panic!("the session refuses it: {other:?}"),
    }
}

/// The two tones of one run as the pair of an XY view.
async fn pair(bench: &Bench) -> TrackPair {
    let [x, y] = tones(bench).await;
    let first = |track: sw_api_types::TrackRef| SeriesChannel { run: track.run, track: track.track, channel: 0 };
    TrackPair { x: first(x), y: first(y) }
}

#[tokio::test(start_paused = true)]
async fn a_track_tells_its_fields_and_what_each_shows_as() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let fields = bench.served.session().fields().of_track(&Bench::person(), track).await.expect("read");
    let shows = |path: &str| fields.iter().find(|field| field.path.as_str() == path).map(|field| field.shows);
    assert_eq!(shows("limit"), Some(FieldShows::Number));
    assert_eq!(shows("drive.Speed.rpm"), Some(FieldShows::Number));
    assert_eq!(shows("mode"), Some(FieldShows::Words));
    assert_eq!(shows("nothing"), None);
}

#[tokio::test(start_paused = true)]
async fn a_field_gets_a_lane_another_goes_over_it_and_each_is_one_undo() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let (limit, hold) = (field(track, "limit"), field(track, "drive.Hold"));
    let before = bench.commands.looks_revision();
    let lane = show(&bench, limit.clone(), FieldPlaceOwned::NewLane).await.expect("shown");
    assert_ne!(bench.commands.looks_revision(), before, "an open timeline takes it");
    assert_eq!(lanes(&bench).await, [vec![limit.clone()]]);

    let over = show(&bench, hold.clone(), FieldPlaceOwned::Over(lane)).await.expect("one unit");
    assert_eq!(over, lane, "the same lane");
    assert_eq!(lanes(&bench).await, [vec![limit.clone(), hold.clone()]]);
    show(&bench, hold.clone(), FieldPlaceOwned::Over(lane)).await.expect("it is there");
    undo(&bench).await;
    assert_eq!(lanes(&bench).await, [vec![limit.clone()]], "the second time was no step of its own");
    undo(&bench).await;
    assert!(lanes(&bench).await.is_empty());

    show(&bench, limit.clone(), FieldPlaceOwned::With(hold.clone())).await.expect("one unit");
    assert_eq!(lanes(&bench).await, [vec![hold, limit]], "both in a new lane");
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_removed_and_an_undo_brings_it_back() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let mode = field(track, "mode");
    let lane = show(&bench, mode.clone(), FieldPlaceOwned::NewLane).await.expect("a state has a lane too");
    bench.served.session().fields().remove_lane(&Bench::person(), lane).await.expect("there");
    assert!(lanes(&bench).await.is_empty());
    undo(&bench).await;
    assert_eq!(lanes(&bench).await, [vec![mode]]);
}

#[tokio::test(start_paused = true)]
async fn a_place_that_does_not_take_the_field_is_refused_and_changes_nothing() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let pair = pair(&bench).await;
    let new = || FieldPlaceOwned::NewLane;
    let with = |path: &str| FieldPlaceOwned::With(field(track, path));
    let refusals = [
        (field(track, "nothing"), new(), SessionError::UnknownField),
        (field(track, "limit"), with("mode"), SessionError::FieldNotNumber),
        (field(track, "mode"), with("limit"), SessionError::FieldNotNumber),
        (field(pair.x.track, ""), new(), SessionError::SamplesHaveLane),
        (field(TrackId(1), ""), new(), SessionError::Lookup { lookup: LookupError::UnknownTrack }),
    ];
    for (own, place, why) in refusals {
        let told = format!("{own:?} at {place:?}");
        assert_eq!(refused(show(&bench, own, place).await), why, "{told}");
    }
    let data = DataRefOwned {
        place: DataPlaceOwned::Project,
        path: DataPathOwned(MaxLen::new("data/iv".to_owned()).expect("short")),
    };
    let column = FieldRefOwned::Column { data, column: MaxLen::new("U".to_owned()).expect("short") };
    assert_eq!(refused(show(&bench, column, new()).await), SessionError::ColumnHasNoTime);
    assert!(lanes(&bench).await.is_empty(), "nothing changed");
}

#[tokio::test(start_paused = true)]
async fn an_axis_shows_a_number_or_a_channel_until_it_is_cleared() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let pair = pair(&bench).await;
    let (cx, session) = (Bench::person(), bench.served.session());
    let fields = session.fields();
    let limit = field(track, "limit");
    fields.put_on_axis(&cx, pair, XyAxis::X, limit.clone()).await.expect("a number");
    fields.put_on_axis(&cx, pair, XyAxis::Y, field(pair.x.track, "")).await.expect("a channel");
    let axes = views(&bench).await.axes;
    let shown: Vec<_> = axes.iter().map(|on| (on.view, on.axis, on.field.clone())).collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.contains(&(pair, XyAxis::X, limit)), "{shown:?}");
    assert!(shown.contains(&(pair, XyAxis::Y, field(pair.x.track, ""))), "{shown:?}");

    let state = fields.put_on_axis(&cx, pair, XyAxis::X, field(track, "mode")).await;
    assert_eq!(refused(state), SessionError::FieldNotNumber);
    let channel = fields.put_on_axis(&cx, pair, XyAxis::X, field(pair.x.track, "7")).await;
    assert_eq!(refused(channel), SessionError::UnknownField);

    fields.clear_axis(&cx, pair, XyAxis::X).await.expect("it has one");
    assert_eq!(views(&bench).await.axes.len(), 1);
    undo(&bench).await;
    assert_eq!(views(&bench).await.axes.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_track_of_a_stream_is_found_by_the_role_and_the_path() {
    let bench = Bench::new();
    let path = "console[0].received";
    assert_eq!(bench.commands.recorded_from("pw0", path), None, "nothing is recorded yet");
    record(&bench, of_pw0(&[path])).await.expect("a tape");
    let (track, name) = bench.commands.recorded_from("pw0", path).expect("recorded");
    assert!(!name.is_empty(), "it has the name of its lane");
    assert!(bench.commands.captures().lanes().expect("read").facts().any(|facts| facts.id == track));
    assert_eq!(bench.commands.recorded_from("pw1", path), None, "another device");
    assert_eq!(bench.commands.recorded_from("pw0", "console[1].received"), None, "another stream");
}

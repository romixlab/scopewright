//! Which lanes a track of any type splits into, read and chosen through the gate (TL-381).

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, TrackId};
use sw_capture::{EventsTrack, Tick, TrackHints};
use sw_own_types_testkit::{PATH, Status, item_crate};
use sw_session_api::{Session as _, SessionError, SplitChoiceOwned, SplitKind, SplitWhy, Splits as _, TrackSplitInfoOwned};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// A closed run of one item, one of each kind in a project: a [Status], or a text of the app's own when `text`.
pub(crate) fn recorded(bench: &Bench, label: &str, text: bool) -> TrackId {
    let captures = bench.commands.captures();
    let mut capture = captures.begin(if text { 2 } else { 1 }).expect("a run");
    let own = item_crate();
    let shape = if text {
        EventsTrack {
            label,
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        }
    } else {
        capture.carry(own).expect("the file defines the type");
        EventsTrack {
            label,
            dimensions: &[],
            item_crate: own.version.clone(),
            item_path: PATH,
            item_wire: own.wire,
            spans: false,
        }
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let bytes = if text { Vec::new() } else { Status::default().bytes() };
    writer.push(Tick(0), Tick(0), 0, &bytes).expect("written");
    captures.show(capture.id()).expect("on its track");
    drop(writer);
    capture.close().expect("closed");
    track
}

async fn read(bench: &Bench, track: TrackId) -> TrackSplitInfoOwned {
    bench.served.session().splits().read(&Bench::person(), track).await.expect("read")
}

async fn choose(bench: &Bench, track: TrackId, choice: SplitChoiceOwned) -> Result<(), CallError<SessionError>> {
    bench.served.session().splits().choose(&Bench::person(), track, choice).await
}

fn only(paths: &[&str]) -> SplitChoiceOwned {
    let paths = paths.iter().map(|path| MaxLen::new((*path).to_owned()).expect("short")).collect();
    SplitChoiceOwned::Only { paths: MaxLen::new(paths).expect("a few") }
}

fn showing(split: &TrackSplitInfoOwned) -> Vec<&str> {
    split.parts.iter().filter(|part| part.shows).map(|part| part.path.as_str()).collect()
}

#[tokio::test(start_paused = true)]
async fn a_track_tells_its_parts_and_keeps_the_lanes_chosen() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let split = read(&bench, track).await;
    let kind = |path: &str| split.parts.iter().find(|part| part.path.as_str() == path).map(|part| part.kind);
    assert_eq!(kind("drive"), Some(SplitKind::State));
    assert_eq!(kind("drive.Speed.rpm"), Some(SplitKind::Number));
    assert_eq!(kind("drive.Speed.note"), Some(SplitKind::Text));
    assert_eq!(kind("last.Err"), Some(SplitKind::Errors));
    assert!(split.parts.iter().all(|part| part.shows), "all, as a new project opens");
    let left: Vec<_> = split.left_out.iter().map(|left| (left.path.as_str(), left.why)).collect();
    assert_eq!(left, [("map", SplitWhy::Long), ("list", SplitWhy::Long)]);

    let seen = bench.commands.splits_made();
    choose(&bench, track, only(&["mode", "limit"])).await.expect("chosen");
    assert_eq!(showing(&read(&bench, track).await), ["mode", "limit"]);
    let (now, new) = bench.commands.splits_since(seen);
    let chosen = sw_lane_split::Choice::Only(["limit".to_owned(), "mode".to_owned()].into());
    assert_eq!(new, [(track, chosen)], "an open timeline takes it");
    assert_eq!(bench.commands.splits_since(now), (now, Vec::new()), "once");

    choose(&bench, track, SplitChoiceOwned::Items).await.expect("chosen");
    assert_eq!(showing(&read(&bench, track).await), [""; 0]);
    choose(&bench, track, SplitChoiceOwned::All).await.expect("chosen");
    assert_eq!(read(&bench, track).await, split);
}

#[tokio::test(start_paused = true)]
async fn a_choice_that_cannot_be_is_refused_and_changes_nothing() {
    let bench = Bench::new();
    let track = recorded(&bench, "status", false);
    let refused = choose(&bench, track, only(&["mode", "nothing"])).await;
    assert!(matches!(refused, Err(CallError::Api(SessionError::UnknownPart))), "{refused:?}");
    assert_eq!(bench.commands.view_layout(), None, "nothing is kept");

    let text = recorded(&bench, "text", true);
    let split = read(&bench, text).await;
    assert!(split.parts.is_empty(), "a text has one lane: {split:?}");
    let refused = choose(&bench, text, SplitChoiceOwned::All).await;
    assert!(matches!(refused, Err(CallError::Api(SessionError::NotSplit))), "{refused:?}");

    let unknown = choose(&bench, TrackId(1), SplitChoiceOwned::All).await;
    let lookup = LookupError::UnknownTrack;
    assert!(
        matches!(unknown, Err(CallError::Api(SessionError::Lookup { lookup: told })) if told == lookup),
        "{unknown:?}"
    );
}

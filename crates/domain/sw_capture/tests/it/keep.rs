//! A track under a keep rule (REC-27): its old data goes once the decoders read it, and stays around what they found.

use crate::{NOW, session};
use eventfull_core::AroundWhat;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_capture::eventfull_store::{EventsWriter, KeepHole, KeepHoleWhy};
use sw_capture::{Capture, Captures, EventsTrack, Tick, TrackHints, TrackId};
use sw_items::keep_rule::{
    StoredKeepAroundOwned, StoredKeepDisk, StoredKeepFull, StoredKeepHung, StoredKeepItemsOwned, TrackKeepRuleOwned,
};
use sw_keeps::{Found, KeepReader, Reads};
use wire_weaver::ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

const MIB: u64 = 1 << 20;
const MS: i64 = 1_000_000;
/// Bytes of an item of the track recorded; one comes each millisecond.
const ITEM: usize = 4 << 10;
/// What a decoder is called.
const READER: (&str, &str) = ("decoder-1", "decoder-1 UART");

const RAW: EventsTrack<'static> = EventsTrack {
    label: "raw",
    dimensions: &[("device", "pw0")],
    item_crate: sw_items::ITEMS_VERSION,
    item_path: "Raw",
    item_wire: sw_items::WIRE,
    spans: false,
};

/// A rule that holds the newest 4 MiB, and 100 ms before and after an error.
fn rule(track: TrackId, hung: StoredKeepHung) -> TrackKeepRuleOwned {
    let around = StoredKeepAroundOwned {
        items: StoredKeepItemsOwned::Errors,
        on: None,
        before: Nanos::new(100 * MS),
        after: Nanos::new(100 * MS),
    };
    TrackKeepRuleOwned {
        track,
        age: None,
        bytes: Some(Count::new(4 * MIB)),
        wait_max: Count::new(64 * MIB),
        kept_max: Count::new(64 * MIB),
        around: MaxLen::new(vec![around]).expect("one"),
        hung,
        full: StoredKeepFull::KeepFirst,
        overview: true,
        disk: StoredKeepDisk::KeptWhileRecording,
    }
}

/// What the store is told of the items a rule names: errors and warnings of every decoder, and nothing that only the app knows.
#[test]
fn the_store_is_told_of_errors_and_warnings_alone() {
    const HOUR: i64 = 3_600_000 * MS;
    let around = |items, on, before| StoredKeepAroundOwned {
        items,
        on,
        before: Nanos::new(before),
        after: Nanos::new(2 * MS),
    };
    let asked = vec![
        around(StoredKeepItemsOwned::Errors, None, 1),
        // a project of an older version may ask for more than the store takes
        around(StoredKeepItemsOwned::Warnings, None, 24 * HOUR),
        around(StoredKeepItemsOwned::Errors, None, -1),
        around(StoredKeepItemsOwned::Errors, Some(TrackId(5)), 1),
        around(StoredKeepItemsOwned::Markers, None, 1),
    ];
    let rule = TrackKeepRuleOwned {
        around: MaxLen::new(asked).expect("five"),
        ..rule(TrackId(1), StoredKeepHung::DropAndTell)
    };
    let held = sw_keeps::store_rule(&rule);
    let told: Vec<_> = held.around.iter().map(|around| (around.what, around.before.get(), around.after.get())).collect();
    let after = 2_000_000;
    let hour = 3_600_000_000_000;
    assert_eq!(
        told,
        [(AroundWhat::Errors, 1, after), (AroundWhat::Warnings, hour, after), (AroundWhat::Errors, 0, after)]
    );
}

/// The id of [RAW], which every run gives it.
fn raw_id() -> TrackId {
    let captures = Captures::in_memory(session(9, NOW)).expect("a store in memory");
    let mut run = captures.begin(1).expect("a run");
    run.add_events(&RAW, TrackHints::default()).expect("a track").0
}

/// A store whose track [RAW] has the rule, a decoder attached to it, and the run that holds it.
fn recording() -> (Captures, Capture, EventsWriter, TrackId) {
    recording_in(
        Captures::in_memory(session(1, NOW)).expect("a store in memory"),
        StoredKeepDisk::KeptWhileRecording,
    )
}

/// [recording] in the store of `captures`, by a rule that wants `disk` of the track on the disk.
fn recording_in(captures: Captures, disk: StoredKeepDisk) -> (Captures, Capture, EventsWriter, TrackId) {
    let track = raw_id();
    let rule = TrackKeepRuleOwned { disk, ..rule(track, StoredKeepHung::DropAndTell) };
    let rules = BTreeMap::from([(track, rule)]);
    captures.keeps().follow(captures.store(), rules).expect("no run to put it on");
    captures.keeps().attach(READER.0, READER.1, Reads::Tracks(Arc::new(|def| def.label == "raw")));
    let mut run = captures.begin(7).expect("a run");
    let (id, events) = run.add_events(&RAW, TrackHints::default()).expect("a track");
    assert_eq!(id, track, "the same track in each run");
    (captures, run, events, track)
}

/// Writes the items numbered `from` up to `to`, of bytes that do not pack.
fn push(events: &mut EventsWriter, (from, to): (u64, u64)) {
    for n in from..to {
        let mut state = n.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let bytes: Vec<u8> = core::iter::repeat_with(|| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .take(ITEM)
        .collect();
        let at = Tick(i64::try_from(n).expect("small") * MS);
        events.push(at, at, 0, &bytes).expect("written");
    }
}

fn holes(captures: &Captures, run: &Capture, track: TrackId) -> Vec<KeepHole> {
    captures.store().dropped_by_rules(run.id(), track)
}

fn reader(captures: &Captures, run: &Capture, track: TrackId) -> KeepReader {
    captures.keep_reader((run.id(), &[track]), READER).expect("the track has a rule")
}

/// Data waits for a decoder that is attached and has not begun on the run.
#[test]
fn nothing_goes_before_a_decoder_attached_has_begun() {
    let (captures, run, mut events, track) = recording();
    push(&mut events, (0, 8_000));
    assert_eq!(holes(&captures, &run, track), [], "it waits");
    let now = captures.store().keep_now((run.id(), track)).expect("in pieces of its own");
    assert!(now.waiting.get() > 8 * MIB, "{now:?}");
    let names: Vec<_> = now.judges.iter().map(|judge| (judge.name.as_str(), judge.is_lost)).collect();
    assert_eq!(names, [(READER.1, false)]);
    captures.keeps().detach(captures.store(), READER.0);
    push(&mut events, (8_000, 12_000));
    assert!(!holes(&captures, &run, track).is_empty(), "a decoder detached holds nothing");
}

/// What a decoder read goes, but for the data around an error it found.
#[test]
fn the_data_around_an_error_stays_and_the_rest_goes() {
    let (captures, run, mut events, track) = recording();
    push(&mut events, (0, 6_000));
    let mut reader = reader(&captures, &run, track);
    let error = Found {
        on: TrackId(5),
        start: Nanos::new(2_000 * MS),
        end: Nanos::new(2_010 * MS),
        line: "no answer",
    };
    reader.found(error, |around| matches!(around.items, StoredKeepItemsOwned::Errors));
    reader.read_to(Nanos::new(5_999 * MS));
    push(&mut events, (6_000, 12_000));
    reader.read_to(Nanos::new(11_999 * MS));
    push(&mut events, (12_000, 16_000));
    let gone = holes(&captures, &run, track);
    assert!(gone.iter().all(|hole| matches!(hole.why, KeepHoleWhy::PastWindow(_))), "{gone:?}");
    let (from, to) = (Tick(1_900 * MS), Tick(2_110 * MS));
    assert!(gone.iter().any(|hole| hole.span.end() <= from), "what was before it went: {gone:?}");
    assert!(gone.iter().any(|hole| hole.span.start() > to), "and what came after: {gone:?}");
    let holds = |hole: &&KeepHole| hole.span.start() <= to && hole.span.end() > from;
    assert!(!gone.iter().any(|hole| holds(&hole)), "all around the error is there: {gone:?}");
    let state = captures.store().run_state(run.id()).expect("the run");
    let why: Vec<_> = state.keep.kept.values().map(|kept| kept.why.as_deref()).collect();
    assert_eq!(why, [Some("no answer")], "it says why it was kept");
    reader.finished();
}

/// A decoder that went without a word holds its data until one of its name goes on, or it is detached.
#[test]
fn a_decoder_that_failed_holds_what_it_did_not_read() {
    let (captures, run, mut events, track) = recording();
    drop(reader(&captures, &run, track));
    push(&mut events, (0, 8_000));
    assert_eq!(holes(&captures, &run, track), []);
    let now = captures.store().keep_now((run.id(), track)).expect("in pieces of its own");
    assert!(now.judges.iter().all(|judge| judge.is_lost), "{now:?}");
    captures.keeps().detach(captures.store(), READER.0);
    push(&mut events, (8_000, 12_000));
    assert!(!holes(&captures, &run, track).is_empty());
}

/// A track without a rule is written as before, and a rule taken off lets nothing more go.
#[test]
fn without_a_rule_all_stays() {
    let (captures, run, mut events, track) = recording();
    captures.keeps().follow(captures.store(), BTreeMap::new()).expect("taken off");
    captures.keeps().detach(captures.store(), READER.0);
    push(&mut events, (0, 12_000));
    assert_eq!(holes(&captures, &run, track), []);
    let plain = Captures::in_memory(session(2, NOW)).expect("a store in memory");
    let mut run = plain.begin(7).expect("a run");
    let (track, _events) = run.add_events(&RAW, TrackHints::default()).expect("a track");
    assert!(plain.store().keep_now((run.id(), track)).is_none(), "no pieces of its own");
}

/// In a project file the old data goes from the disk too, the newest part lies there whatever the rule asks, and the hole is there
/// once the file is opened anew.
#[test]
fn in_a_project_file_the_old_data_goes_too() {
    for (disk, writes_window) in [(StoredKeepDisk::KeptWhileRecording, true), (StoredKeepDisk::Everything, false)] {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("long.wwt");
        let (captures, run, mut events, track) =
            recording_in(Captures::open(&path, 1, session(1, NOW)).expect("a new project file"), disk);
        captures.keeps().detach(captures.store(), READER.0);
        assert!(captures.lies_in_file());
        assert_eq!(captures.keeps().writes_window((run.id(), track)), writes_window, "{disk:?}");
        push(&mut events, (0, 12_000));
        let gone = holes(&captures, &run, track);
        assert!(!gone.is_empty(), "{disk:?}");
        let id = run.id();
        drop(events);
        run.close().expect("closed");
        let gone = captures.store().dropped_by_rules(id, track);
        drop(captures);
        let again = Captures::open(&path, 2, session(2, NOW)).expect("opened anew");
        assert_eq!(again.store().dropped_by_rules(id, track), gone, "the same hole");
    }
}

/// A rule that wants nothing on the disk cannot be at work in a file: the recording runs, and holds the track whole.
#[test]
fn a_rule_for_nothing_on_the_disk_has_no_effect_in_a_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = Captures::open(&dir.path().join("long.wwt"), 1, session(1, NOW)).expect("a new project file");
    let (captures, run, mut events, track) = recording_in(captures, StoredKeepDisk::Nothing);
    push(&mut events, (0, 12_000));
    assert_eq!(holes(&captures, &run, track), []);
    assert!(captures.store().keep_now((run.id(), track)).is_none(), "no pieces of its own");
}

/// A rule changed to one that wants nothing on the disk lets nothing more go in a file, and is no error.
#[test]
fn a_rule_changed_to_nothing_on_the_disk_ends_in_a_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = Captures::open(&dir.path().join("long.wwt"), 1, session(1, NOW)).expect("a new project file");
    let (captures, run, _events, track) = recording_in(captures, StoredKeepDisk::KeptWhileRecording);
    let at = (run.id(), track);
    assert!(captures.store().keep_rule(at).is_some());
    let nothing = TrackKeepRuleOwned { disk: StoredKeepDisk::Nothing, ..rule(track, StoredKeepHung::DropAndTell) };
    captures.keeps().follow(captures.store(), BTreeMap::from([(track, nothing)])).expect("no error");
    assert!(captures.store().keep_rule(at).is_none(), "all stays from now on");
    assert!(!captures.keeps().writes_window(at));
}

//! The session's store in a project file: opened, sealed, and copied to a new file with its runs.

mod keep;
mod recorder;

use sw_capture::{CaptureError, Captures, ClockKey, ClockPlace, EventsTrack, Tick, TrackHints};
use sw_session_clock::{RunPlace, SessionClock, is_estimated};

/// Nanoseconds in a day.
const DAY: i64 = 86_400_000_000_000;
/// When the sessions of the tests start, in UTC: 2026-12-17 00:00.
const NOW: Tick = Tick(1_797_465_600_000_000_000);

/// A track of text items.
const TEXT: EventsTrack<'static> = EventsTrack {
    label: "text",
    dimensions: &[],
    item_crate: sw_items::ITEMS_VERSION,
    item_path: "Text",
    item_wire: sw_items::WIRE,
    spans: false,
};

/// The clock of session `n`, started at `wall_zero`.
fn session(n: u8, wall_zero: Tick) -> SessionClock {
    SessionClock::new([n; 16], wall_zero)
}

/// A run written in a project file is in the copy a transfer makes, and the copy is open to write.
#[test]
fn a_transfer_copies_the_runs_to_a_new_file_and_opens_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let first = Captures::open(&dir.path().join("first.wwt"), 1, session(1, NOW)).expect("a new project file");
    let run = first.begin(7).expect("a run");
    let id = run.id();
    run.close().expect("the run closed");
    first.seal().expect("the piece sealed");
    let to = dir.path().join("copy.wwt");
    let copy = first.transfer(&to, 2).expect("copied");
    assert!(to.exists(), "the copy is a file");
    assert!(copy.store().project().state().runs.contains_key(&id), "the copy holds the run");
    let next = copy.begin(8).expect("the copy takes a new run");
    assert!(next.id() != id, "a new run");
    next.close().expect("closed");
}

/// A transfer is refused onto a file that exists and while a run is written, and leaves no file behind.
#[test]
fn a_transfer_is_refused_onto_a_file_or_while_a_run_is_written() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let taken = dir.path().join("taken.wwt");
    let other = Captures::open(&taken, 1, session(1, NOW)).expect("a project file");
    drop(other);
    let captures = Captures::open(&dir.path().join("first.wwt"), 1, session(1, NOW)).expect("a project file");
    assert!(matches!(captures.transfer(&taken, 2), Err(CaptureError::Store(_))), "a file is there");
    let run = captures.begin(7).expect("a run");
    let to = dir.path().join("copy.wwt");
    assert!(matches!(captures.transfer(&to, 2), Err(CaptureError::Store(_))), "the run is written");
    assert!(!to.exists(), "a refused transfer leaves nothing");
    run.close().expect("closed");
}

/// A store in memory has no file to copy.
#[test]
fn a_store_in_memory_is_not_transferred() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = Captures::in_memory(session(1, NOW)).expect("a store in memory");
    assert!(captures.store().path().is_none(), "no file");
    let to = dir.path().join("copy.wwt");
    assert!(matches!(captures.transfer(&to, 2), Err(CaptureError::Store(_))), "refused");
    assert!(!to.exists(), "nothing written");
}

/// A run of a session a day before sits a day before the new session's start, the new session's runs where it counts.
#[test]
fn a_run_of_a_day_before_is_placed_a_day_before() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("days.wwt");
    let before = Captures::open(&path, 1, session(1, Tick(NOW.0 - DAY))).expect("a new project file");
    let mut run = before.begin(7).expect("a run");
    run.add_events(&TEXT, TrackHints::default()).expect("a track");
    let old = run.id();
    run.close().expect("closed");
    before.seal().expect("sealed");
    drop(before);
    let now = Captures::open(&path, 2, session(2, NOW)).expect("the project again");
    assert_ne!(now.clock().key(), session(1, NOW).key(), "each session's clock has its own key");
    let first = session(1, NOW).key();
    assert_eq!(
        now.place_of(old).expect("described"),
        Some(RunPlace { clock: first, at: ClockPlace::starting_at(Tick(-DAY)) }),
        "a day before tick 0"
    );
    let mut run = now.begin(8).expect("a run");
    run.add_events(&TEXT, TrackHints::default()).expect("a track");
    assert_eq!(
        now.place_of(run.id()).expect("described"),
        Some(RunPlace::own(now.clock().key())),
        "the session's own run"
    );
    run.close().expect("closed");
    let graph = now.store().clock_graph().expect("the graph");
    assert!(
        graph.has_path(now.clock().key(), ClockKey(ww_tape::UNIX_CLOCK_KEY.get())),
        "the session is anchored"
    );
    assert!(!is_estimated(now.clock().key()), "a session's own anchor is known");
}

/// A session with no run is anchored in the project all the same, so what it notes places once opened again.
#[test]
fn a_session_without_runs_is_anchored_in_the_project() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("empty.wwt");
    let first = session(1, Tick(NOW.0 - DAY));
    drop(Captures::open(&path, 1, first).expect("a new project file"));
    let now = Captures::open(&path, 2, session(2, NOW)).expect("the project again");
    assert_eq!(
        now.placement().place(first.key()),
        Some(ClockPlace::starting_at(Tick(-DAY))),
        "the first session's clock placed"
    );
}

/// A project file another writer holds is refused as locked, and opens to read beside the writer.
#[test]
fn a_file_another_writer_holds_is_locked_and_opens_to_read() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("held.wwt");
    let writer = Captures::open(&path, 1, session(1, NOW)).expect("a project file");
    let run = writer.begin(7).expect("a run");
    let id = run.id();
    let Err(refused) = Captures::open(&path, 2, session(2, NOW)) else {
        panic!("a second writer is refused")
    };
    assert!(refused.locked(), "refused for the lock");
    let reader = Captures::open_read(&path, 2, session(2, NOW)).expect("opens to read");
    assert!(reader.store().project().state().runs.contains_key(&id), "the reader sees the writer's run");
    let writers = reader.placement().place(session(1, NOW).key());
    assert_eq!(writers, Some(ClockPlace::SESSION), "the writer's clock placed on the reader's, both zero at NOW");
    assert!(reader.begin(8).is_err(), "a reader writes nothing");
    run.close().expect("closed");
    let missing = Captures::open(&dir.path().join("dir/none.wwt"), 1, session(1, NOW));
    assert!(missing.is_err_and(|error| !error.locked()), "another failure is no lock");
}

/// A run that a later run hides over its track is dropped all the same: its hidden put is taken back first.
#[test]
fn a_run_hidden_by_a_later_run_is_dropped() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = Captures::open(&dir.path().join("hidden.wwt"), 1, session(1, NOW)).expect("a project file");
    let mut ids = Vec::new();
    for job in [7, 8] {
        let mut run = captures.begin(job).expect("a run");
        let (track, _) = run.add_events(&TEXT, TrackHints::default()).expect("a track");
        ids.push((run.id(), track));
        run.close().expect("closed");
    }
    captures.seal().expect("sealed");
    let [(old, track), (new, same)] = ids.as_slice() else {
        panic!("two runs")
    };
    assert_eq!(track, same, "both runs hold the track");
    captures.show(*old).expect("shown");
    captures.show(*new).expect("shown over it");
    captures.drop_run(*old).expect("dropped");
    let stack = captures.store().stack(*track);
    assert!(stack.iter().all(|layer| layer.run != *old), "nothing shows the dropped run: {stack:?}");
    let shown: Vec<_> = captures.store().layers(*track).iter().map(|layer| layer.run).collect();
    assert_eq!(shown, [*new], "the later run still shows");
}

/// A clock that counts the time of day has its place also where the PC's clock was set forward since the session
/// started: its tick 0, the Unix epoch, then lies before the start of the session's own map.
#[test]
fn a_clock_of_the_time_of_day_has_its_place_after_the_pc_clock_was_set_forward() {
    let captures = Captures::in_memory(session(1, NOW)).expect("a store in memory");
    for (nonce, forward) in [(7, -DAY), (8, 0), (9, 1), (10, DAY)] {
        let clock = captures.file_clock(nonce);
        let zero = Tick(-NOW.0 - forward);
        captures.place_file(clock, zero).expect("placed");
        assert_eq!(
            captures.placement().place(clock),
            Some(ClockPlace::starting_at(zero)),
            "set forward by {forward} ns"
        );
    }
}

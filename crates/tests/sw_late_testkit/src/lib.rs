//! An events track with items that came late to it: those that start before a stretch of the track that is closed, which the
//! store keeps in a backfill run beside the run.
//!
//! [LateTrack] writes such a track in memory. A reader is tested on it while it is written, and after [LateTrack::close].

use sw_capture::eventfull_store::{EventsWriter, LateRead, RunSnapshot};
use sw_capture::{Capture, Captures, EventsTrack, RunId, Tick, TrackHints, TrackId};
use sw_session_clock::SessionClock;

/// The run and the ordinal there of an item: what names it for good.
pub type Named = (RunId, u64);

/// An events track that is written, in a run and a store of its own.
pub struct LateTrack {
    /// The captures of its store.
    pub captures: Captures,
    /// Its run.
    pub run: RunId,
    /// The track.
    pub track: TrackId,
    capture: Capture,
    writer: EventsWriter,
}

/// A track of [LateTrack] whose run closed.
pub struct ClosedTrack {
    /// The captures of its store.
    pub captures: Captures,
    /// Its run.
    pub run: RunId,
    /// The track.
    pub track: TrackId,
}

/// A track of the app's own items of type `path`, such as `Text`.
pub fn of_items(path: &str) -> EventsTrack<'_> {
    EventsTrack {
        label: "late",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: path,
        item_wire: sw_items::WIRE,
        spans: false,
    }
}

impl LateTrack {
    /// The track `shape`, empty, in a store in memory.
    ///
    /// # Panics
    ///
    /// When the store does not take it.
    pub fn new(shape: &EventsTrack<'_>) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (track, writer) = capture.add_events(shape, TrackHints::default()).expect("a track");
        Self { captures, run: capture.id(), track, capture, writer }
    }

    /// A track of texts with `a`, `c` and `d` at the ticks 10, 30 and 40, and `b` at 20, which came late.
    ///
    /// # Panics
    ///
    /// When the store does not take them.
    pub fn of_texts() -> Self {
        let mut made = Self::new(&of_items("Text"));
        for (at, text) in [(10, "a"), (30, "c"), (40, "d")] {
            made.push(at, text.as_bytes());
        }
        made.push_late(20, b"b");
        made
    }

    /// Writes `item` at the tick `at`.
    ///
    /// # Panics
    ///
    /// When the store does not take it.
    pub fn push(&mut self, at: i64, item: &[u8]) {
        self.writer.push(Tick(at), Tick(at), 0, item).expect("the item is written");
    }

    /// Closes what the track holds so far, then writes `item` at the tick `at` before the end of that.
    ///
    /// # Panics
    ///
    /// When the store does not take it, or does not keep it as a late one.
    pub fn push_late(&mut self, at: i64, item: &[u8]) {
        self.writer.seal().expect("what was written is final");
        let before = self.came_late();
        self.push(at, item);
        assert_eq!(self.came_late(), before + 1, "the item at {at} came late");
    }

    /// How many items came late to it.
    fn came_late(&self) -> u64 {
        self.snapshot().tracks.get(&self.track).map_or(0, |track| track.late_items())
    }

    /// The run as its writer holds it now.
    pub fn snapshot(&self) -> RunSnapshot {
        self.capture.snapshot()
    }

    /// Ends the run.
    ///
    /// # Panics
    ///
    /// When it does not close.
    pub fn close(self) -> ClosedTrack {
        let Self { captures, run, track, capture, writer } = self;
        drop(writer);
        capture.close().expect("the run closes");
        ClosedTrack { captures, run, track }
    }
}

impl ClosedTrack {
    /// What names the late items, in the order of their starts.
    ///
    /// # Panics
    ///
    /// When the store does not read them.
    pub fn late(&self) -> Vec<Named> {
        late_of(&self.captures, (self.run, self.track))
    }
}

/// What names the late items of `track` of `run`, in the order of their starts.
///
/// # Panics
///
/// When the store does not read them.
pub fn late_of(captures: &Captures, (run, track): (RunId, TrackId)) -> Vec<Named> {
    let late = captures.store().late(run, track, LateRead::Whole).expect("the late items read");
    late.map_or_else(Vec::new, |late| late.names(0..late.len()).collect())
}

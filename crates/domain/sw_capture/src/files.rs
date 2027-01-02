//! The runs of files, each on a clock of its own (FILE-13).
//!
//! A file's samples count from its first sample, on a clock of the file's run. The project sets that clock on UTC
//! ([WALL_CLOCK]) by one manual segment, an offset: where the file starts. A move puts the segment anew, so the
//! run's bytes stay as written and every track, layer and result on its clock moves with it. A copy of the run
//! written anew (FILE-10) counts on the same clock, so it stands where the run stood.

use crate::{Capture, CaptureError, Captures, record};
use eventfull_core::{CallOwned, DropMapSegment, TypedItemOwned};
use eventfull_store::StoreError;
use eventfull_time::{Clock, ClockKey, ClockMap, ClockOrigin, Tick};
use std::sync::{Arc, PoisonError};
use sw_session_clock::{FILE_SEGMENT_FROM as SEGMENT_FROM, PRODUCER, WALL_CLOCK};
use ww_tape::Segment;

impl Captures {
    /// The clock of the file run of nonce `nonce` begun in this session: a key no other run's clock has.
    pub fn file_clock(&self, nonce: u64) -> ClockKey {
        let root = ww_tape::api_root_id(PRODUCER);
        let session = self.session.key().0.to_le_bytes();
        let nonce = nonce.to_le_bytes();
        let segments = [Segment::Name("file"), Segment::Key(&session), Segment::Key(&nonce)];
        ClockKey(ww_tape::clock_key(root, &segments, 0).get())
    }

    /// The clock with the key `clock`, one of [Self::file_clock]: nanoseconds from the first sample of a file.
    ///
    /// # Errors
    ///
    /// [CaptureError::Clock] when no such clock can be made.
    pub fn clock_of_file(clock: ClockKey) -> Result<Clock, CaptureError> {
        Clock::with_tick_resolution(clock, ClockOrigin::MediaStart, sw_session_clock::nanoseconds(), "file".into())
            .map_err(CaptureError::Clock)
    }

    /// Begins the run of a file, told from the session's other runs by `nonce`, its samples counted on `clock`, a clock
    /// of [Self::file_clock], from the file's first. Its record holds `application`, what the file said of itself
    /// (FILE-6).
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the run, such as one of the same nonce.
    pub fn begin_file(&self, nonce: u64, clock: ClockKey, application: Option<TypedItemOwned>) -> Result<Capture, CaptureError> {
        let mut writer = self.store.begin_run(&record(application), self.run_options(nonce))?;
        let clock = Self::clock_of_file(clock)?;
        let number = writer.add_clock(&clock)?;
        Ok(Capture {
            writer,
            clock: number,
            ticks_per_second: clock.ticks_per_second().expect("a clock of nanoseconds counts time"),
            bundles: self.hashes(),
            store: Arc::downgrade(&self.store),
            keeps: self.keeps.clone(),
            ruled: Vec::new(),
            unfinished: self.unfinished.clone(),
        })
    }

    /// Sets file clock `clock` on the session's clock, its tick 0 at `at`, in place of where it stood before.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the segment or its clocks cannot be read again;
    /// [CaptureError::Unplaced] for an `at` past the years a clock's ticks reach.
    pub fn place_file(&self, clock: ClockKey, at: Tick) -> Result<(), CaptureError> {
        sw_session_clock::put_anchor(&self.store, &self.map_of_file(clock, at)?)?;
        self.reread_places()
    }

    /// The call that sets file clock `clock` with its tick 0 at `at`, for an edit that an undo takes back. Once it is made,
    /// [Self::reread_places] is due.
    ///
    /// # Errors
    ///
    /// [CaptureError::Unplaced] for an `at` past the years a clock's ticks reach.
    pub fn place_file_call(&self, clock: ClockKey, at: Tick) -> Result<CallOwned, CaptureError> {
        Ok(sw_session_clock::anchor_call(&self.map_of_file(clock, at)?))
    }

    /// The map that sets file clock `clock` on UTC with its tick 0 at `at` of the session's clock.
    fn map_of_file(&self, clock: ClockKey, at: Tick) -> Result<ClockMap, CaptureError> {
        let wall = at.0.checked_add(self.session.wall_zero().0);
        let from = wall.and_then(|wall| wall.checked_add(SEGMENT_FROM.0));
        let from = from.ok_or(CaptureError::Unplaced(clock))?;
        // TODO(FILE-38): S2 places a file's clock with the length of its step
        Ok(ClockMap::offset(clock, WALL_CLOCK, SEGMENT_FROM, Tick(from)))
    }

    /// Whether `clock` is a file's own, set on UTC by [Self::place_file], which may set it anew.
    ///
    /// # Errors
    ///
    /// [StoreError] when the project's clocks cannot be read.
    pub fn is_file_clock(&self, clock: ClockKey) -> Result<bool, StoreError> {
        let graph = self.store.clock_graph()?;
        let placed = graph.current(clock, WALL_CLOCK).filter(|current| current.manual);
        Ok(placed.is_some_and(|current| current.map.segments().iter().any(|segment| segment.a0() == SEGMENT_FROM)))
    }

    /// Takes back where file clock `clock` stands, for the run of a file that did not open.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the call or its clocks cannot be read again.
    pub fn unplace_file(&self, clock: ClockKey) -> Result<(), CaptureError> {
        let drop = DropMapSegment {
            from: clock,
            to: WALL_CLOCK,
            a0: SEGMENT_FROM,
            from_run: None,
            to_run: None,
        };
        self.store.call(CallOwned::DropMapSegment(drop))?;
        self.reread_places()
    }

    /// Reads again where the clocks of the project's runs sit on the session's, after an entry that may have set one.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the project's clocks cannot be read.
    pub fn reread_places(&self) -> Result<(), CaptureError> {
        let placement = sw_session_clock::placement(&self.store.clock_graph()?, self.session.key());
        *self.placement.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(placement);
        Ok(())
    }
}

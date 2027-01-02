//! The reads of the tracks of a session's tapes: what each is, its items, its numbers, how it grows.
//!
//! `sw_commands` answers the reads of `capture` with them. A read asks a [TrackHost], the session, for its tapes, its
//! clock and where work that takes long runs.
//!
//! The tapes are locked only to find a track and take a snapshot of its run; the reading itself holds no lock.

mod clocks;
mod extents;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
mod held;
mod in_file;
mod items;
mod live;
pub mod marks;
mod numbers;
mod over;
mod runs;
mod samples;
mod stats;
mod steps;
mod sure;
mod values;
mod wait;

use core::ops::Range;
use std::sync::{Arc, MutexGuard};
use sw_actors::clipped;
use sw_api_types::{LimitError, LookupError, SessionTime, TimeRange, TrackRef};
use sw_capture::eventfull_store::StoreError;
use sw_capture::{ClockPlace, Tick};
use sw_capture_api::{CaptureError, NAME_MAX, SCAN_MAX, TRACKS_PAGE_MAX, TrackFilterOwned, TrackInfoOwned, TrackPageOwned};
use sw_describe::Describers;
use sw_reader::{ALL_TIME, ItemDecoder, ReadError, TrackReader, TrackSource};
use sw_session::Tapes;
use sw_session_host::calls::invalid;
use sw_session_host::{Clock, Tasks};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

pub use extents::extents_of;
use held::Found;
pub use held::{Held, Placed, Precedence};
pub use in_file::source_in_file;
pub use items::{item, page, passes as item_passes, value_at};
pub use live::live;
pub use numbers::{
    HeldNumber, HeldNumbers, NoNumbers, NumberPick, NumbersAt, NumbersWanted, TIMES_MAX, TrackNumbersWanted, WANTED_MAX, numbers_at,
    numbers_in, numbers_of_tracks, numbers_of_tracks_at,
};
pub use over::{NumberSeries, NumbersOver, SAMPLES_MAX, SERIES_MAX, numbers_over};
pub use runs::{SourceRun, runs_of};
pub use samples::samples;
pub use stats::{measure, summary};
pub use steps::{Step, Within, steps_of};
pub use values::values_at;
pub use wait::wait_item;

/// What a read answers.
pub type Reply<T> = Result<T, CallError<CaptureError>>;

/// What a read needs of the session it reads.
pub trait TrackHost: Send + Sync {
    /// The session's tapes, held for as long as the guard lives.
    fn tapes(&self) -> MutexGuard<'_, Tapes>;

    /// The session's clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// Where a read that takes long runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// How the items of each type the app knows are told as text (AI-20).
    fn describers(&self) -> &Describers;
}

/// A track opened for reading.
pub struct Opened<'a> {
    /// What the track is.
    pub info: &'a TrackInfoOwned,
    /// Reads its items.
    pub reader: TrackReader<'a>,
    /// Tells its items as values.
    pub decoder: &'a ItemDecoder,
    /// When its run began, and how long it was written: to the end of its recording, or to now. Of a run on no tape,
    /// from its first item to the end of its last.
    written: Range<Tick>,
    /// What tells how far off its values may be.
    sure: sure::Sure<'a>,
}

/// A page of the tracks that pass `filter`, after the track `after`: the tapes oldest first, their runs oldest first,
/// then the runs on no tape; of each its device tracks, the lanes of its acts, its I2C and SPI tracks, then the others. The
/// definitions of the runs the page needs are read, and no more.
///
/// # Errors
///
/// An invalid argument for a limit of 0, a [LookupError] for a cursor the session does not have.
pub fn tracks(session: &impl TrackHost, filter: &TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
    let limit = page_limit(2, limit, TRACKS_PAGE_MAX)?;
    let mut held = Held::of(session)?;
    let mut page: Vec<TrackInfoOwned> = Vec::new();
    // the cursor, until it is reached
    let mut skipping = after;
    for mut run in held.runs_from(after)? {
        let found = match held.tracks(&mut run, session.describers()) {
            Ok(found) => found,
            Err(error) => {
                // the other runs are still listed; a read of a track of this one tells that it fails
                marks::not_read(&error);
                Vec::new()
            }
        };
        let mut infos = found.into_iter().map(|found| found.info);
        if let Some(after) = skipping.take() {
            infos.by_ref().find(|info| info.track == after).ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        }
        page.extend(infos.filter(|info| passes(filter, info)));
        if page.len() > limit {
            break;
        }
    }
    let more = page.len() > limit;
    page.truncate(limit);
    let next = page.last().filter(|_| more).map(|info| info.track);
    Ok(TrackPageOwned {
        tracks: MaxLen::new(page).expect("at most TRACKS_PAGE_MAX"),
        next,
    })
}

/// Whether the track `info` passes `filter`.
fn passes(filter: &TrackFilterOwned, info: &TrackInfoOwned) -> bool {
    let holds = |text: &str, name: &str| text.to_lowercase().contains(&name.to_lowercase());
    let named = |name: &str| holds(&info.name, name) || info.file.as_ref().is_some_and(|file| holds(file, name));
    filter.tape.is_none_or(|tape| info.tape == Some(tape))
        && filter.source.as_ref().is_none_or(|source| info.source.as_ref() == Some(source))
        && filter.name.as_ref().is_none_or(|name| named(name))
}

/// Finds `track` in `session`, to be opened.
///
/// # Errors
///
/// A [LookupError] for a track the session does not have, an internal error when the store does not read.
pub fn find(session: &impl TrackHost, track: TrackRef) -> Reply<Placed> {
    Held::of(session)?.track(session, track)
}

impl<'a> Opened<'a> {
    /// Opens the track found for reading.
    ///
    /// # Errors
    ///
    /// [CaptureError::Limit] for a track with too many late items, an internal error when the store does not read.
    pub fn new(placed: &'a Placed) -> Reply<Self> {
        Self::open(&placed.found, (&placed.source, placed.place), placed.written.as_ref())
    }

    /// Opens the track `found`, its items read from `source` and its clock at `place` on the session's, of a run written
    /// over `written`.
    fn open(found: &'a Found, (source, place): (&'a TrackSource, ClockPlace), written: Option<&Range<Tick>>) -> Reply<Self> {
        let info = &found.info;
        let refused = |error| match error {
            ReadError::TooManyLate { max } => CallError::Api(too_many(max)),
            ReadError::Store(error) => unread(&error),
            ReadError::Steps(error) => Error::internal(error.to_string()).into(),
        };
        let reader = TrackReader::open(source, info.track.track, place, SCAN_MAX).map_err(refused)?;
        let reader = reader.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        let sure = sure::Sure::open(found, source, place).map_err(refused)?;
        let written = match written {
            Some(run) if found.made => told(&reader, run).map_err(|error| unread(&error))?,
            Some(run) => run.clone(),
            None => spanned(&reader).map_err(|error| unread(&error))?.unwrap_or(Tick(0)..Tick(0)),
        };
        Ok(Self { info, reader, decoder: &found.decoder, written, sure })
    }

    /// Refuses a read that decodes every item of `range` when there are too many.
    fn scannable(&self, range: &Range<Tick>) -> Reply<()> {
        let items = self.reader.count(range).map_err(|e| unread(&e))?;
        if items.get() > SCAN_MAX as u64 {
            return Err(CallError::Api(too_many(SCAN_MAX)));
        }
        Ok(())
    }
}

/// How long a track was filled whose items a caller gave their times, on a run written over `run`: as long as the run
/// when they lie in it, else from the first item to the last. A script may tell of a time before its run, or after.
fn told(reader: &TrackReader<'_>, run: &Range<Tick>) -> Result<Range<Tick>, StoreError> {
    let outside = spanned(reader)?.filter(|items| items.start < run.start || items.end > run.end);
    Ok(outside.unwrap_or_else(|| run.clone()))
}

/// From the start of the first item of `reader` to the end of the last; `None` when it has none.
fn spanned(reader: &TrackReader<'_>) -> Result<Option<Range<Tick>>, StoreError> {
    let first = reader.items(&ALL_TIME)?.next().transpose()?;
    let last = reader.last_at(Tick(i64::MAX))?;
    Ok(first.zip(last).map(|(first, last)| first.start..last.end))
}

/// The limit of a page as argument `arg` gives it, at most `max`.
fn page_limit(arg: u8, limit: u16, max: usize) -> Reply<usize> {
    if limit == 0 {
        return Err(invalid(arg, "a page holds at least one"));
    }
    Ok(usize::from(limit).min(max))
}

/// The answer to what the session does not have.
pub fn unknown(lookup: LookupError) -> CallError<CaptureError> {
    CallError::Api(CaptureError::Lookup { lookup })
}

/// More than `max` at once.
///
/// # Panics
///
/// For a limit past what a `u32` holds, which no limit of the contract is.
pub fn too_many(max: usize) -> CaptureError {
    let max = u32::try_from(max).expect("a limit fits u32");
    CaptureError::Limit { limit: LimitError::TooMany { max } }
}

/// The store could not read a track: the caller is told no more than that, the log holds the cause.
pub fn unread(error: &StoreError) -> CallError<CaptureError> {
    marks::not_read(error);
    Error::internal("the track could not be read".to_owned()).into()
}

/// A read that failed, as another area tells it: what the session does not have as the `lookup` error of that area, any other
/// refusal as a track that is not available.
pub fn told_by<E>(error: CallError<CaptureError>, lookup: impl FnOnce(LookupError) -> E) -> CallError<E> {
    match error {
        CallError::Api(CaptureError::Lookup { lookup: missing }) => CallError::Api(lookup(missing)),
        CallError::Api(other) => Error::unavailable(other.to_string()).into(),
        CallError::Common(error) => CallError::Common(error),
        other => Error::internal(other.to_string()).into(),
    }
}

fn name(text: &str) -> MaxLen<String, NAME_MAX> {
    MaxLen::new(clipped(text, NAME_MAX)).expect("clipped to NAME_MAX")
}

/// `at` as a tick of the store.
pub fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

/// `range` in ticks of the store.
pub fn ticks(range: TimeRange) -> Range<Tick> {
    tick(range.start)..tick(range.end)
}

/// The tick `at` as session time.
pub fn time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

#[cfg(test)]
mod tests {
    use super::fixtures::placed;
    use super::*;

    #[test]
    fn a_range_of_exactly_scan_max_items_is_scannable() {
        let placed = placed(SCAN_MAX + 1);
        let opened = Opened::new(&placed).expect("readable");
        let within = Tick(0)..Tick(SCAN_MAX as i64);
        assert!(opened.scannable(&within).is_ok(), "the range holds exactly SCAN_MAX items");
    }

    #[test]
    fn a_read_past_scan_max_items_is_refused() {
        let placed = placed(SCAN_MAX + 1);
        let refused = Opened::new(&placed).expect("readable").scannable(&ALL_TIME);
        let expected = CaptureError::Limit { limit: LimitError::TooMany { max: SCAN_MAX as u32 } };
        assert!(matches!(&refused, Err(CallError::Api(error)) if *error == expected), "{refused:?}");
    }
}

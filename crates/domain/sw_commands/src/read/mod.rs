//! `capture`'s reads of the tracks of the session's tapes: what each is, its items, its numbers, how it grows.
//!
//! The tapes are locked only to find a track and take a snapshot of its run; the reading itself holds no lock.

mod asked;
mod found;
mod held;
mod items;
mod live;
mod samples;
mod stats;

use crate::marks;
use crate::record::too_many;
use crate::state::Session;
use core::ops::Range;
use held::Held;
use sw_actors::clipped;
use sw_api_types::{LookupError, SessionTime, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{CaptureError, NAME_MAX, SCAN_MAX, TRACKS_PAGE_MAX, TrackFilterOwned, TrackInfoOwned, TrackPageOwned};
use sw_reader::{ALL_TIME, ItemDecoder, ReadError, TrackReader};
use sw_session_host::calls::invalid;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

pub(crate) use asked::{Questions, ask, listed};
pub(crate) use found::found;
pub(crate) use held::Placed;
pub(crate) use items::{item, page, passes as item_passes, value_at};
pub(crate) use live::live;
pub(crate) use samples::samples;
pub(crate) use stats::{measure, summary};

/// What a read answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// A track opened for reading.
pub(crate) struct Opened<'a> {
    pub(crate) info: &'a TrackInfoOwned,
    pub(crate) reader: TrackReader<'a>,
    pub(crate) decoder: &'a ItemDecoder,
    /// When its run began, and how long it was written: to the end of its recording, or to now. Of a run on no tape,
    /// from its first item to the end of its last.
    written: Range<Tick>,
}

/// A page of the tracks that pass `filter`, after the track `after`: the tapes oldest first, their runs oldest first,
/// then the runs on no tape; of each its device tracks, the lanes of its acts, its I2C tracks, then the others. The
/// definitions of the runs the page needs are read, and no more.
pub(crate) fn tracks(session: &Session, filter: &TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
    let limit = page_limit(2, limit, TRACKS_PAGE_MAX)?;
    let mut held = Held::of(session)?;
    let mut page: Vec<TrackInfoOwned> = Vec::new();
    // the cursor, until it is reached
    let mut skipping = after;
    for mut run in held.runs_from(after)? {
        let found = match held.tracks(&mut run, &session.describers) {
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
pub(crate) fn find(session: &Session, track: TrackRef) -> Reply<Placed> {
    Held::of(session)?.track(session, track)
}

impl<'a> Opened<'a> {
    /// Opens the track found for reading.
    pub(crate) fn new(placed: &'a Placed) -> Reply<Self> {
        let info = &placed.found.info;
        let reader = TrackReader::open(&placed.source, info.track.track, placed.shift, SCAN_MAX).map_err(|error| match error {
            ReadError::TooManyLate { max } => CallError::Api(too_many(max)),
            ReadError::Store(error) => unread(&error),
        })?;
        let reader = reader.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        let written = match &placed.written {
            Some(run) if placed.found.made => told(&reader, run).map_err(|error| unread(&error))?,
            Some(run) => run.clone(),
            None => spanned(&reader).map_err(|error| unread(&error))?.unwrap_or(Tick(0)..Tick(0)),
        };
        Ok(Self { info, reader, decoder: &placed.found.decoder, written })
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

fn unknown(lookup: LookupError) -> CallError<CaptureError> {
    CallError::Api(CaptureError::Lookup { lookup })
}

/// The store could not read a track: the caller is told no more than that, the log holds the cause.
pub(crate) fn unread(error: &StoreError) -> CallError<CaptureError> {
    marks::not_read(error);
    Error::internal("the track could not be read".to_owned()).into()
}

fn name(text: &str) -> MaxLen<String, NAME_MAX> {
    MaxLen::new(clipped(text, NAME_MAX)).expect("clipped to NAME_MAX")
}

pub(crate) fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

pub(crate) fn ticks(range: TimeRange) -> Range<Tick> {
    tick(range.start)..tick(range.end)
}

pub(crate) fn time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sw_api_types::{LimitError, RunId};
    use sw_capture::{Captures, EventsTrack, Ticks, TrackHints};
    use sw_capture_api::TrackKind;

    /// A track of its own run, holding `items` items, from tick 0 on, one apart.
    pub(crate) fn placed(items: usize) -> Placed {
        placed_apart(items, Ticks(1))
    }

    /// As [placed], `step` apart.
    pub(crate) fn placed_apart(items: usize, step: Ticks) -> Placed {
        let captures = Captures::in_memory(sw_capture::SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let shape = EventsTrack {
            label: "text",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        };
        let (id, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        for at in 0..items {
            let at = Tick(at as i64 * step.0);
            writer.push(at, at, 0, b"x").expect("the item is written");
        }
        writer.seal().expect("what was written is final");
        let info = TrackInfoOwned {
            track: TrackRef { run: RunId { record: [0; 16], nonce: 0 }, track: id },
            source: None,
            name: name("text"),
            file: None,
            computed_from: MaxLen::default(),
            kind: TrackKind::Points,
            tape: None,
            open: true,
            on_timeline: false,
        };
        let source = sw_reader::TrackSource::Written { run: capture.snapshot(), cache: captures.store().cache().clone() };
        Placed::of_test(info, source, Ticks(0))
    }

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

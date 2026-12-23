//! `capture`'s reads of the tracks of the session's tapes: what each is, its items, its numbers, how it grows.
//!
//! The tapes are locked only to find a track and take a snapshot of its run; the reading itself holds no lock.

mod items;
mod live;
mod stats;

use crate::calls::invalid;
use crate::marks;
use crate::record::too_many;
use crate::sources::source_ref;
use crate::state::Session;
use core::ops::Range;
use std::sync::Arc;
use sw_actors::clipped;
use sw_api_types::{LookupError, RoleOwned, RunId, SessionTime, SourceRefOwned, TapeId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TrackShape};
use sw_capture_api::{CaptureError, NAME_MAX, SCAN_MAX, TRACKS_PAGE_MAX, TrackFilterOwned, TrackInfoOwned, TrackKind, TrackPageOwned};
use sw_describe::Describers;
use sw_items::ITEMS_CRATE;
use sw_items::act::ACT_PATH;
use sw_items::i2c::I2C_CALL_PATH;
use sw_items::script::SCRIPT_ITEM_PATH;
use sw_reader::{ItemDecoder, ReadError, TrackReader};
use sw_session::{MadeTracks, Run, RunKind, Tapes};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

pub(crate) use items::{item, page, value_at};
pub(crate) use live::live;
pub(crate) use stats::{measure, summary};

/// What a read answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// A track opened for reading.
struct Opened {
    info: TrackInfoOwned,
    reader: TrackReader,
    decoder: ItemDecoder,
    /// When its run began, and how long it has been written: to the end of its recording, or to now.
    written: Range<Tick>,
}

/// The place of a track in the session.
struct Found {
    info: TrackInfoOwned,
    decoder: ItemDecoder,
}

/// A page of the tracks that pass `filter`, after the track `after`: the tapes oldest first, their runs oldest first,
/// each with its device tracks, then the lanes of its acts, then its I2C tracks, then those a caller made.
pub(crate) fn tracks(session: &Session, filter: &TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
    let limit = page_limit(2, limit, TRACKS_PAGE_MAX)?;
    let mut all: Vec<(TapeId, TrackInfoOwned)> = {
        let tapes = session.tapes();
        let store = tapes.captures().store();
        let runs = tapes.list().iter().flat_map(|tape| tape.runs().iter().map(|run| (tape.id(), run)));
        runs.flat_map(|(tape, run)| in_run(run, store, &session.describers).map(move |found| (tape, found.info)))
            .collect()
    };
    if let Some(after) = after {
        let at = all.iter().position(|(_, info)| info.track == after);
        let at = at.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        all.drain(..=at);
    }
    let mut passing = all.into_iter().filter(|(tape, info)| passes(filter, *tape, info)).map(|(_, info)| info);
    let page: Vec<_> = passing.by_ref().take(limit).collect();
    let next = passing.next().and_then(|_| page.last()).map(|info| info.track);
    Ok(TrackPageOwned {
        tracks: MaxLen::new(page).expect("at most TRACKS_PAGE_MAX"),
        next,
    })
}

/// Whether the track `info` of a run of `tape` passes `filter`.
fn passes(filter: &TrackFilterOwned, tape: TapeId, info: &TrackInfoOwned) -> bool {
    let named = |name: &str| info.name.to_lowercase().contains(&name.to_lowercase());
    filter.tape.is_none_or(|filtered| filtered == tape)
        && filter.source.as_ref().is_none_or(|source| info.source.as_ref() == Some(source))
        && filter.name.as_ref().is_none_or(|name| named(name))
}

/// The tracks of `run` while the session writes it, and the sound track of a file run (FILE-2).
fn in_run<'a>(run: &'a Run, store: &'a Store, describers: &'a Describers) -> impl Iterator<Item = Found> + 'a {
    let id = run.id();
    let devices = run.devices().iter().filter(|_| run.is_written()).map(move |device| Found {
        info: TrackInfoOwned {
            track: TrackRef { run: id, track: device.id },
            source: Some(source_ref(&device.source.role, &device.source.stream)),
            name: name(&device.source.stream.name),
            kind: kind_of(device.source.shape()),
        },
        decoder: ItemDecoder::device(&device.source, describers),
    });
    let lanes = run.who().into_iter().flat_map(sw_session::WhoTrack::lanes).map(move |(track, actor)| Found {
        info: lane_info(id, track, actor),
        decoder: told(describers, ACT_PATH),
    });
    let buses = run.buses().tracks().filter(|_| run.is_written()).map(move |(track, role, bus)| Found {
        info: TrackInfoOwned {
            track: TrackRef { run: id, track },
            source: bus_source(role, bus),
            name: name(&format!("I2C {bus}")),
            kind: TrackKind::Spans,
        },
        decoder: told(describers, I2C_CALL_PATH),
    });
    let made = run.made().into_iter().flat_map(MadeTracks::tracks).filter(|_| run.is_written());
    let made = made.map(move |track| Found {
        info: TrackInfoOwned {
            track: TrackRef { run: id, track: track.id() },
            source: None,
            name: name(track.name()),
            kind: kind_of(track.shape()),
        },
        decoder: told(describers, SCRIPT_ITEM_PATH),
    });
    let sound = sound_found(run, store, id);
    devices.chain(lanes).chain(buses).chain(made).chain(sound)
}

/// The kind of a track of `shape` as a list shows it.
fn kind_of(shape: TrackShape) -> TrackKind {
    match shape {
        TrackShape::Points => TrackKind::Points,
        TrackShape::Spans => TrackKind::Spans,
        TrackShape::Series => TrackKind::Series,
        TrackShape::State => TrackKind::State,
    }
}

/// The decoder of the items of `sw_items`' type at `path`, told by its describer among `describers`.
fn told(describers: &Describers, path: &str) -> ItemDecoder {
    describers
        .of(ITEMS_CRATE, path)
        .map_or_else(ItemDecoder::untyped, |describer| ItemDecoder::told(Arc::clone(describer)))
}

/// The sound track of a file run (FILE-2), named by the run's own file: a run placed onto an earlier file's track
/// writes under that file's name (FILE-4).
#[cfg(not(target_arch = "wasm32"))]
fn sound_found<'a>(run: &'a Run, store: &'a Store, id: RunId) -> impl Iterator<Item = Found> + 'a {
    (run.kind() == RunKind::File)
        .then(|| sw_sound::sound_track(store, id).ok().flatten())
        .flatten()
        .map(move |(track, file)| (track, run.file().map_or(file, str::to_owned)))
        .map(move |(track, file)| Found {
            info: TrackInfoOwned {
                track: TrackRef { run: id, track },
                source: None,
                name: name(&format!("{} {file}", sw_sound::LABEL)),
                kind: TrackKind::Series,
            },
            decoder: ItemDecoder::untyped(),
        })
        .into_iter()
}

/// The browser opens no sound files, so a run has no sound track there.
#[cfg(target_arch = "wasm32")]
fn sound_found<'a>(_run: &'a Run, _store: &'a Store, _id: RunId) -> impl Iterator<Item = Found> + 'a {
    std::iter::empty()
}

/// The bus `bus` of the device of `role` as a source; `None` for a path longer than a source's.
fn bus_source(role: &str, bus: &str) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(bus.to_owned()).ok()?,
    })
}

/// The lane of `actor`'s acts as a list shows it.
fn lane_info(run: RunId, track: TrackId, actor: &str) -> TrackInfoOwned {
    TrackInfoOwned {
        track: TrackRef { run, track },
        source: None,
        name: name(&format!("Who {actor}")),
        kind: TrackKind::Spans,
    }
}

impl Opened {
    /// Opens `track` for reading.
    fn new(session: &Session, track: TrackRef) -> Reply<Self> {
        let now = Tick(session.clock.now().raw());
        let (found, run, written, cache) = {
            let tapes = session.tapes();
            let store = tapes.captures().store();
            let held = run_of(&tapes, track)?;
            let found = in_run(held, store, &session.describers).find(|found| found.info.track == track);
            let found = found.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
            // TODO(TL-7): read the tracks of a closed run from the project
            let run = held.snapshot().ok_or_else(|| unknown(LookupError::UnknownTrack))?;
            let written = tick(held.start())..held.end().map_or(now, tick);
            (found, run, written, store.cache().clone())
        };
        let reader = TrackReader::open(&run, track.track, &cache, SCAN_MAX).map_err(|error| match error {
            ReadError::TooManyLate { max } => CallError::Api(too_many(max)),
            ReadError::Store(error) => unread(&error),
        })?;
        let reader = reader.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        let Found { info, decoder } = found;
        Ok(Self { info, reader, decoder, written })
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

/// The run that holds `track`.
fn run_of(tapes: &Tapes, track: TrackRef) -> Reply<&Run> {
    let found = tapes.run(track.run).map(|(_, run)| run);
    found.ok_or_else(|| unknown(LookupError::UnknownTape))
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
fn unread(error: &sw_capture::eventfull_store::StoreError) -> CallError<CaptureError> {
    marks::not_read(error);
    Error::internal("the track could not be read".to_owned()).into()
}

fn name(text: &str) -> MaxLen<String, NAME_MAX> {
    MaxLen::new(clipped(text, NAME_MAX)).expect("clipped to NAME_MAX")
}

fn tick(at: SessionTime) -> Tick {
    Tick(at.raw())
}

fn ticks(range: TimeRange) -> Range<Tick> {
    tick(range.start)..tick(range.end)
}

fn time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::LimitError;
    use sw_capture::{Captures, EventsTrack, TrackHints};
    use sw_reader::ALL_TIME;

    /// A track of its own run, holding `items` items, from tick 0 on, one apart.
    fn opened(items: usize) -> Opened {
        let captures = Captures::in_memory(sw_capture::SessionClock::new([1; 16], sw_capture::Tick(0))).expect("a store in memory");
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
            writer.push(Tick(at as i64), Tick(at as i64), 0, b"x").expect("the item is written");
        }
        writer.seal().expect("what was written is final");
        let run = capture.snapshot();
        let reader = TrackReader::open(&run, id, captures.store().cache(), SCAN_MAX)
            .expect("readable")
            .expect("the run has it");
        let info = TrackInfoOwned {
            track: TrackRef { run: RunId { record: [0; 16], nonce: 0 }, track: id },
            source: None,
            name: name("text"),
            kind: TrackKind::Points,
        };
        Opened {
            info,
            reader,
            decoder: told(&crate::describe::describers(), ACT_PATH),
            written: Tick(0)..Tick(items as i64),
        }
    }

    #[test]
    fn a_range_of_exactly_scan_max_items_is_scannable() {
        let opened = opened(SCAN_MAX + 1);
        let within = Tick(0)..Tick(SCAN_MAX as i64);
        assert!(opened.scannable(&within).is_ok(), "the range holds exactly SCAN_MAX items");
    }

    #[test]
    fn a_read_past_scan_max_items_is_refused() {
        let opened = opened(SCAN_MAX + 1);
        let refused = opened.scannable(&ALL_TIME);
        let expected = CaptureError::Limit { limit: LimitError::TooMany { max: SCAN_MAX as u32 } };
        assert!(matches!(&refused, Err(CallError::Api(error)) if *error == expected), "{refused:?}");
    }
}

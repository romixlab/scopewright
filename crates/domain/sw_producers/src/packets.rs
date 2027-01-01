//! The packets of a capture that pass a display filter, as a frames track of their own (NET-7).
//!
//! The frames come over as they are, so a Packets panel, a decoder or a further filter reads the result as it reads the
//! capture. The filter is that of `net.packets` ([sw_net::Filter]); one that asks for a connection by its number takes
//! the numbers from the headers a decoder wrote ([Streams]).

use super::edge::Behind;
use super::follow::Follow;
use eventfull_core::eventfull_time::Clock;
use eventfull_core::{ClockSpan, RunId, TrackId};
use eventfull_core::{Tick, TickSpan, Ticks};
use eventfull_follow::{Cause, EventsInput, EventsProducer, InputError, InputReads, LateInput, Progress, RecordError};
use eventfull_store::describe::{derived_dimensions, track_def_id};
use eventfull_store::{
    ChainReader, CloseAs, EventItem, EventsWriter, JoinedReads, PieceSources, RunClosed, RunOptions, Store, StoreError, StoreWriter,
};
use sw_api_types::TrackRef;
use sw_net::{Filter, FilterError, NoStreams, Streams, Walk, is_frames};
use sw_net_items::Frame;
use wire_weaver::shrink_wrap;
use ww_api::prelude::*;
use ww_self::signature::Resolve;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::{ClockNum, TrackDefOwned, TrackKey, TrackNum, TrackRepeat};

/// The id of the producer in its runs' records.
pub const PRODUCER: &str = "scopewright_packets";
/// The key of a packet lane's identity, its dimensions those derived of the input's.
const TRACK_KEY: u64 = 0x7ac4_e751;

/// The packets of a frames track that pass a filter being written.
pub type Packets = Follow<Producer>;

/// The settings of one packet lane, as its run keeps them.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq))]
pub struct Settings<'i> {
    /// The display filter its packets pass.
    pub filter: &'i str,
    /// The stretch of the input read, on its clock: packets starting outside it are left out. None: the whole input.
    pub span: Option<TickSpan>,
    /// Which of several packet lanes of one input this is: 0 the first.
    #[default = 0]
    pub instance: u32,
    /// The result track's label, its lane's title. None: the filter itself, cut where it is long.
    #[default = None]
    pub label: Option<&'i str>,
}

impl SettingsOwned {
    /// The label of the result's track.
    fn title(&self) -> &str {
        let max = self.filter.floor_char_boundary(eventfull_follow::LABEL_LEN_MAX);
        self.label.as_deref().unwrap_or_else(|| self.filter.get(..max).unwrap_or(&self.filter))
    }

    /// The filter they hold, once they are checked.
    fn read(&self) -> Result<Filter, Error> {
        let is_label = self.label.as_deref().is_none_or(eventfull_follow::label_in_range);
        if !is_label || self.span.is_some_and(|span| span.start() >= span.end()) {
            return Err(Error::Settings);
        }
        Filter::parse(&self.filter).map_err(Error::Filter)
    }

    /// Whether a packet at `at` lies in the span read.
    fn has(&self, at: Tick) -> bool {
        self.span.is_none_or(|span| span.start() <= at && at < span.end())
    }
}

/// Why a packet lane is refused or stopped.
#[derive(Debug)]
pub enum Error {
    /// The filter is none.
    Filter(FilterError),
    /// The span is empty, or the label is or is too long.
    Settings,
    /// The input is no events track the producer reads.
    Input(InputError),
    /// The input's items are no captured frames.
    NotFrames,
    /// The filter asks for the connections of the packets, which are not known.
    Streams(NoStreams),
    /// An item of the input is no frame: the file is damaged.
    Damaged(shrink_wrap::Error),
    /// The result's record was not made.
    Record(RecordError),
    /// The store refused a read or a write.
    Store(StoreError),
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Filter(error) => error.fmt(f),
            Self::Settings => f.write_str("the span is empty, or the label is or has more than 64 bytes"),
            Self::Input(error) => write!(f, "input: {error}"),
            Self::NotFrames => f.write_str("the track holds no captured frames"),
            Self::Streams(error) => error.fmt(f),
            Self::Damaged(error) => write!(f, "an item of the track is no frame: {error:?}"),
            Self::Record(error) => write!(f, "record: {error}"),
            Self::Store(error) => write!(f, "store: {error}"),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Filter(error) => Some(error),
            Self::Input(error) => Some(error),
            Self::Streams(error) => Some(error),
            Self::Record(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Settings | Self::NotFrames | Self::Damaged(_) => None,
        }
    }
}

/// The connections of the packets of `frames`, where `filter` asks for them; an error where the track holds no packets.
fn streams_of(store: &Store, frames: TrackRef, filter: &Filter) -> Result<Option<Streams>, Error> {
    if !is_frames(store, frames)? {
        return Err(Error::NotFrames);
    }
    filter.asks_streams().then(|| Streams::of(store, frames)).transpose().map_err(Error::Streams)
}

/// Whether the packet `item` lies in the span of `settings` and passes `filter`, its connections those of `walk`.
fn passes((settings, filter): (&SettingsOwned, &Filter), item: &EventItem, walk: Option<&mut Walk<'_>>) -> Result<bool, Error> {
    let at = Tick(item.start);
    if !settings.has(at) {
        return Ok(false);
    }
    let frame = Frame::from_ww_bytes(&item.payload).map_err(Error::Damaged)?;
    Ok(sw_net::passes(filter, (at, &frame), walk)?)
}

/// The packets that pass, written as they are read: a run of its own with one frames track.
pub struct Producer {
    /// The input, with the packets that came late to it.
    late: LateInput,
    /// The connections of the packets, where the filter asks for them.
    streams: Option<Streams>,
    /// The input's next packet to read.
    next: u64,
    run: StoreWriter,
    def: TrackDefOwned,
    out: Passing,
}

/// The packets that pass, as they are written.
struct Passing {
    settings: SettingsOwned,
    filter: Filter,
    events: EventsWriter,
    written: u64,
}

impl Passing {
    /// Writes `item` where it passes, its connections those of `walk`.
    fn write(&mut self, item: &EventItem, walk: Option<&mut Walk<'_>>) -> Result<(), Error> {
        if passes((&self.settings, &self.filter), item, walk)? {
            self.events.push(Tick(item.start), Tick(item.end), item.flags, &item.payload)?;
            self.written += 1;
        }
        Ok(())
    }
}

impl Producer {
    /// Writes those of `reads` that pass, from the next one up to the place `end`.
    fn write_to(&mut self, reads: &JoinedReads<'_>, end: u64) -> Result<(), Error> {
        let headers = self.streams.as_ref().map(Streams::headers).transpose()?;
        let from = reads.start(self.next)?.map_or(Tick(i64::MAX), Tick);
        let mut walk = headers.as_ref().map(|headers| headers.walk(from)).transpose()?;
        for item in reads.iter_items(self.next..end)? {
            self.out.write(&item?, walk.as_mut())?;
        }
        self.next = end;
        Ok(())
    }

    /// Writes at most `most` of the packets that came late to the input of `reads`, as they come: they lie in the
    /// backfill run of the result. How many are left.
    fn write_late(&mut self, reads: JoinedReads<'_>, most: Count<Item, u64>) -> Result<u64, Error> {
        let headers = self.streams.as_ref().map(Streams::headers).transpose()?;
        let late = self.late.late(&self.run)?;
        self.late.take(late, reads, most.get(), |_, item| {
            let mut walk = headers.as_ref().map(|headers| headers.walk(Tick(item.start))).transpose()?;
            self.out.write(&item, walk.as_mut())
        })
    }
}

impl EventsProducer for Producer {
    type Settings = SettingsOwned;
    type Error = Error;
    const PRODUCER: &'static str = PRODUCER;

    fn cause(error: &Error) -> Cause {
        match error {
            Error::Filter(_) | Error::Settings | Error::Streams(_) => Cause::Settings,
            Error::Input(_) | Error::NotFrames => Cause::Input,
            Error::Damaged(_) | Error::Record(_) | Error::Store(_) => Cause::Fault,
        }
    }

    fn begin<P: PieceSources>(
        store: &Store,
        (input_run, reader, input): (RunId, &ChainReader<P>, TrackId),
        settings: &SettingsOwned,
        mut options: RunOptions,
        _resolve: Resolve<'_, '_>,
    ) -> Result<Self, Error> {
        let filter = settings.read()?;
        let EventsInput { def: input_def, clock, .. } = EventsInput::of(reader, input).map_err(Error::Input)?;
        let streams = streams_of(store, TrackRef { run: input_run, track: input }, &filter)?;

        eventfull_follow::carry(&input_def, &reader.described().bundles, &mut options);
        let range = settings.span.map(|span| ClockSpan { clock: clock.key(), span });
        // this repository's commit is not known to a crate of it
        let krate = eventfull_follow::producer_crate!(crate, "");
        let record = eventfull_follow::record(PRODUCER, &krate, settings, (input_run, &input_def), range, &mut options);
        let mut run = store.begin_run(&record.map_err(Error::Record)?, options)?;
        let number = run.add_clock(&clock)?;
        let def = Self::result_def(&input_def, (number, &clock), settings)?;
        let events = run.add_events_track(&def)?;
        Ok(Self {
            late: LateInput::begin(store, (input_run, input)),
            streams,
            next: 0,
            run,
            def,
            out: Passing { settings: settings.clone(), filter, events, written: 0 },
        })
    }

    /// The input's frames track again, labelled as the settings say.
    fn result_def(input: &TrackDefOwned, (number, _): (u32, &Clock), settings: &SettingsOwned) -> Result<TrackDefOwned, Error> {
        Ok(TrackDefOwned {
            number: TrackNum::new(1),
            key: TrackKey(TRACK_KEY),
            clock: ClockNum::new(number),
            dimensions: derived_dimensions(input, "packets", settings.instance),
            items: input.items.clone(),
            label: settings.title().to_owned(),
            repeat: TrackRepeat::Stream,
            kind: input.kind.clone(),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        })
    }

    fn def(&self) -> &TrackDefOwned {
        &self.def
    }

    fn run(&self) -> &StoreWriter {
        &self.run
    }

    fn written(&self) -> u64 {
        self.out.written
    }

    fn late_left(&self) -> u64 {
        self.late.left()
    }

    fn catch_up_by<P: PieceSources + Sync>(&mut self, reader: &ChainReader<P>, items_max: u64) -> Result<Progress, Error> {
        let InputReads { reads, end, sealed } = self.late.reads(&self.run, reader)?;
        // items a run kept in memory dropped are gone: on from the first held
        self.next = self.next.max(reads.first().unwrap_or(self.next));
        let first = self.next;
        let end = end.min(first.saturating_add(items_max)).max(first);
        self.write_to(&reads, end)?;
        let left = if end < sealed {
            0
        } else {
            self.write_late(reads, Count::new(items_max.saturating_sub(end - first).max(1)))?
        };
        Ok(Progress { sealed: sealed.saturating_add(left), read: end })
    }

    fn seal(&mut self) -> Result<(), Error> {
        Ok(self.out.events.seal()?)
    }

    fn finish(mut self) -> Result<RunClosed, Error> {
        self.out.events.seal()?;
        drop(self.out);
        self.late.note_left(&self.run, track_def_id(&self.def))?;
        Ok(self.run.close(CloseAs::Closed)?)
    }
}

impl Behind for Producer {
    /// A packet that passes is written as it is read.
    fn behind(_settings: &SettingsOwned, _clock: &Clock) -> Option<Ticks> {
        Some(Ticks(0))
    }
}

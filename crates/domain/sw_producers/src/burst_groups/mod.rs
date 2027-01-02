//! The bursts of a bursts track, each with its decay, its ring and its group (TL-388), as an events track of their own.
//!
//! It reads the bursts for where they lie, and the series they were found in for their samples. Groups need every burst,
//! so the bursts are measured as they come and written together at the end. The maths is [sw_burst_maths]'s: the same
//! recording gives the same groups on every PC.

mod measured;
mod signal;

use super::edge::Behind;
use super::follow::Follow;
use super::recorded;
use eventfull_core::eventfull_time::Clock;
use eventfull_core::{Burst, ClockSpan, EventsDef, ItemsOwned, RunId, Tick, TickSpan, Ticks, TrackId, TrackKindOwned};
use eventfull_follow::{Cause, EventsInput, EventsProducer, InputError, InputReads, LateInput, Progress, RecordError};
use eventfull_store::describe::{derived_dimensions, track_def_id};
use eventfull_store::{
    ChainReader, CloseAs, EventsWriter, JoinedReads, PieceSources, RunClosed, RunOptions, Store, StoreError, StoreWriter,
};
use measured::{Found, Rows, row};
use signal::Signal;
use std::collections::VecDeque;
use sw_burst_maths::{GroupError, GroupsAsked, Terms};
use sw_items::burst_group::GROUPED_BURST_PATH;
use wire_weaver::shrink_wrap;
use ww_api::prelude::*;
use ww_self::signature::Resolve;
use ww_si::exact_units::Range;
use ww_si::exact_units::prefix::Centi;
use ww_si::exact_units::units::{Item, Ratio, Sample};
use ww_si::{Count, Fixed};
use ww_tape::{ClockNum, Ends, TrackDefOwned, TrackKey, TrackNum, TrackRepeat};

/// The id of the producer in its runs' records.
pub const PRODUCER: &str = "scopewright_burst_groups";
/// The key of the identity of a lane of grouped bursts, its dimensions those derived of the input's.
const TRACK_KEY: u64 = 0xb0a5_6709;
/// Most bursts of one result: they are held until all are measured.
pub const BURSTS_MAX: usize = 100_000;
/// Most bursts one call measures, so that a job reports progress and stops between calls.
const CALL_BURSTS_MAX: u64 = 256;
/// A call stops once it has read this many samples.
const CALL_SAMPLES_MAX: Count<Sample, u32> = Count::new(1 << 22);

/// The bursts of a bursts track being measured and grouped.
pub type BurstGroups = Follow<Producer>;

/// The settings of one lane of grouped bursts, as its run keeps them.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Settings {
    /// Looks for a second exponential in a decay.
    pub second: bool,
    /// What bursts are compared by.
    pub by: By,
    /// The sizes that count, where sizes are compared.
    pub sizes: Sizes,
    /// How many groups. None: as many as lie clearly apart.
    pub groups: Option<Count<Item, u8, Range<1, 32>>>,
    /// The fewest bursts of a group. None: from how many bursts there are.
    pub least: Option<Count<Item, u16, Range<2, 1000>>>,
    /// The greatest distance of a burst to its group, in percent of the usual distance there.
    pub reach: Fixed<Ratio, Centi, u16>,
    /// The stretch of the input read, on its clock: bursts starting outside it are left out. None: the whole input.
    pub span: Option<TickSpan>,
    /// Which of several such lanes of one input this is: 0 the first.
    #[default = 0]
    pub instance: u32,
}

/// What bursts are compared by.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum By {
    /// The sizes that are turned on.
    Sizes,
    /// The shape.
    Shape,
    /// The shape and the sizes that are turned on.
    Both,
}

/// The sizes of a burst that count.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Sizes {
    /// Its length.
    pub length: bool,
    /// Its peak.
    pub peak: bool,
    /// Its energy.
    pub energy: bool,
    /// Its decay time.
    pub decay: bool,
    /// Its ring frequency.
    pub frequency: bool,
    /// The time since the burst before.
    pub spacing: bool,
}

impl Settings {
    /// Whether they are in range: something to compare by, a reach above 0 and a span that is not empty.
    fn are_right(&self) -> bool {
        let Sizes { length, peak, energy, decay, frequency, spacing } = self.sizes;
        let is_compared = match self.by {
            By::Sizes => [length, peak, energy, decay, frequency, spacing].contains(&true),
            By::Shape | By::Both => true,
            By::Unknown(_) => false,
        };
        is_compared && self.reach.get() > 0 && self.span.is_none_or(|span| span.start() < span.end())
    }

    /// Whether a burst that starts at `at` lies in the span read.
    fn has(&self, at: Tick) -> bool {
        self.span.is_none_or(|span| span.start() <= at && at < span.end())
    }

    const fn terms(&self) -> Terms {
        if self.second { Terms::UpToTwo } else { Terms::One }
    }

    fn asked(&self) -> GroupsAsked {
        GroupsAsked {
            groups: self.groups,
            least: self.least,
            reach: f64::from(self.reach.get()) / 100.0,
        }
    }
}

/// Why grouped bursts are refused or stopped.
#[derive(Debug)]
pub enum Error {
    /// Nothing to compare by, no reach, or an empty span.
    Settings,
    /// The input, or the series its bursts were found in, is no track the producer reads.
    Input(InputError),
    /// The input is no result of bursts found in a series.
    NotBursts,
    /// An item of the input is no burst: the file is damaged.
    Damaged(shrink_wrap::Error),
    /// The input holds more bursts than one result takes.
    TooMany,
    /// A burst was measured at a value its item does not hold.
    Range,
    /// A burst was not encoded.
    Encode(shrink_wrap::Error),
    /// The bursts cannot be compared.
    Groups(GroupError),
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
            Self::Settings => f.write_str("nothing is compared, the reach is 0, or the span is empty"),
            Self::Input(error) => write!(f, "input: {error}"),
            Self::NotBursts => f.write_str("the track holds no bursts found in a series"),
            Self::Damaged(error) => write!(f, "an item of the track is no burst: {error:?}"),
            Self::TooMany => write!(f, "the track holds more than {BURSTS_MAX} bursts: group those of a span"),
            Self::Range => f.write_str("a burst has a value out of range"),
            Self::Encode(error) => write!(f, "a burst was not encoded: {error:?}"),
            Self::Groups(error) => write!(f, "groups: {error}"),
            Self::Record(error) => write!(f, "record: {error}"),
            Self::Store(error) => write!(f, "store: {error}"),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Input(error) => Some(error),
            Self::Groups(error) => Some(error),
            Self::Record(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Settings | Self::NotBursts | Self::Damaged(_) | Self::TooMany | Self::Range | Self::Encode(_) => None,
        }
    }
}

/// Whether track `track` of run `run` of `store` holds bursts that the detector found in a series.
pub fn is_bursts(store: &Store, (run, track): (RunId, TrackId)) -> bool {
    let is_events = || super::follow::follows(store, (run, track));
    recorded::input_of::<eventfull_bursts::Settings>(store, run, eventfull_bursts::PRODUCER).is_some() && is_events()
}

/// The bursts as they are measured: a run of its own with one events track, written at the end.
pub struct Producer {
    /// The input, with the bursts that came late to it.
    late: LateInput,
    settings: Settings,
    /// The series the bursts were found in.
    signal: Signal,
    /// The input's next burst to take.
    next: u64,
    /// Where the burst taken last ended, one that is left out too.
    before: Option<Tick>,
    /// The bursts taken and not measured: the detector reads samples that the writer of the series has not sealed yet.
    waiting: VecDeque<Found>,
    rows: Rows,
    run: StoreWriter,
    def: TrackDefOwned,
    events: EventsWriter,
    written: u64,
}

/// Why the bursts that wait are not measured further in a call.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stopped {
    /// None waits whose samples are there.
    Done,
    /// The call has read enough.
    Enough,
}

impl Producer {
    /// Takes the bursts of `reads` from the next one up to the place `end`, those that lie in the span read.
    fn take(&mut self, reads: &JoinedReads<'_>, end: u64) -> Result<(), Error> {
        for item in reads.iter_items(self.next..end.max(self.next))? {
            let item = item?;
            let found = Found {
                start: Tick(item.start),
                end: Tick(item.end),
                before: self.before.replace(Tick(item.end)),
                burst: Burst::from_ww_bytes(&item.payload).map_err(Error::Damaged)?,
            };
            self.next += 1;
            if !self.settings.has(found.start) {
                continue;
            }
            if self.rows.len() + self.waiting.len() >= BURSTS_MAX {
                return Err(Error::TooMany);
            }
            self.waiting.push_back(found);
        }
        Ok(())
    }

    /// Measures the bursts that wait and whose samples are sealed, or all where `is_last`, until `left` samples are read.
    fn measure(&mut self, left: &mut usize, is_last: bool) -> Result<Stopped, Error> {
        if self.waiting.is_empty() {
            return Ok(Stopped::Done);
        }
        let timeline = self.signal.timeline()?;
        while let Some(found) = self.waiting.pop_front_if(|found| is_last || self.signal.is_sealed(found.end)) {
            let samples = self.signal.read(&timeline, &found)?;
            self.rows.push(row(&found, &samples, (self.signal.rates(), self.settings.terms()))?);
            *left = left.saturating_sub(samples.len().max(1));
            if *left == 0 {
                return Ok(Stopped::Enough);
            }
        }
        Ok(Stopped::Done)
    }

    /// Writes every burst with its group.
    fn write(&mut self) -> Result<(), Error> {
        for (start, end, burst) in self.rows.grouped(&self.settings)? {
            let payload = burst.to_ww_bytes_owned().map_err(Error::Encode)?;
            self.events.push(start, end, 0, &payload)?;
            self.written += 1;
        }
        Ok(())
    }
}

/// Has the run carry the types of this repository's items, once.
fn carry_items(options: &mut RunOptions) {
    let items = &sw_items::ITEMS;
    if options.bundles.iter().all(|(hash, _)| hash != items.hash) {
        options.bundles.push((items.hash.to_vec(), items.bundle.to_vec()));
    }
}

impl EventsProducer for Producer {
    type Settings = Settings;
    type Error = Error;
    const PRODUCER: &'static str = PRODUCER;

    fn cause(error: &Error) -> Cause {
        match error {
            Error::Settings | Error::Groups(_) => Cause::Settings,
            Error::Input(_) | Error::NotBursts => Cause::Input,
            Error::Damaged(_) | Error::TooMany | Error::Range | Error::Encode(_) | Error::Record(_) | Error::Store(_) => Cause::Fault,
        }
    }

    fn begin<P: PieceSources>(
        store: &Store,
        (input_run, reader, input): (RunId, &ChainReader<P>, TrackId),
        settings: &Settings,
        mut options: RunOptions,
        _resolve: Resolve<'_, '_>,
    ) -> Result<Self, Error> {
        if !settings.are_right() {
            return Err(Error::Settings);
        }
        let EventsInput { def: input_def, clock, .. } = EventsInput::of(reader, input).map_err(Error::Input)?;
        let found = recorded::input_of::<eventfull_bursts::Settings>(store, input_run, eventfull_bursts::PRODUCER);
        let (series, found) = found.ok_or(Error::NotBursts)?;
        let signal = Signal::open(store, series, found.channel)?;

        carry_items(&mut options);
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
            settings: *settings,
            rows: Rows::on(signal.rates().tick),
            signal,
            next: 0,
            before: None,
            waiting: VecDeque::new(),
            run,
            def,
            events,
            written: 0,
        })
    }

    /// An events track of spans, one a burst.
    fn result_def(input: &TrackDefOwned, (number, _): (u32, &Clock), settings: &Settings) -> Result<TrackDefOwned, Error> {
        Ok(TrackDefOwned {
            number: TrackNum::new(1),
            key: TrackKey(TRACK_KEY),
            clock: ClockNum::new(number),
            dimensions: derived_dimensions(input, "burst groups", settings.instance),
            items: ItemsOwned::ShrinkWrap(sw_items::type_ref_owned(GROUPED_BURST_PATH)),
            label: format!("{} groups", input.label),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Events(EventsDef { ends: Ends::Spans, flags: false }),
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
        self.written
    }

    fn late_left(&self) -> u64 {
        self.late.left()
    }

    fn catch_up_by<P: PieceSources + Sync>(&mut self, reader: &ChainReader<P>, items_max: u64) -> Result<Progress, Error> {
        let InputReads { reads, end, sealed } = self.late.reads(&self.run, reader)?;
        // items a run kept in memory dropped are gone: on from the first held
        self.next = self.next.max(reads.first().unwrap_or(self.next));
        self.signal.refresh()?;
        let mut left = CALL_SAMPLES_MAX.get() as usize;
        let mut stopped = self.measure(&mut left, false)?;
        if stopped == Stopped::Done {
            let most = self.next.saturating_add(items_max.min(CALL_BURSTS_MAX));
            self.take(&reads, end.min(most))?;
            stopped = self.measure(&mut left, false)?;
        }
        self.late.count(&self.run)?;
        // one that waits for its samples is done with at the end, whether they come or not
        let waiting = if stopped == Stopped::Enough { self.waiting.len() as u64 } else { 0 };
        Ok(Progress { sealed, read: self.next.saturating_sub(waiting) })
    }

    fn seal(&mut self) -> Result<(), Error> {
        Ok(self.events.seal()?)
    }

    fn finish(mut self) -> Result<RunClosed, Error> {
        self.signal.refresh()?;
        let mut all = usize::MAX;
        self.measure(&mut all, true)?;
        self.write()?;
        self.events.seal()?;
        drop(self.events);
        self.late.note_left(&self.run, track_def_id(&self.def))?;
        Ok(self.run.close(CloseAs::Closed)?)
    }
}

impl Behind for Producer {
    /// Nothing is complete before every burst is measured.
    fn behind(_settings: &Settings, _clock: &Clock) -> Option<Ticks> {
        None
    }
}

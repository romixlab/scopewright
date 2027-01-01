//! What a program writes: tracks of a run of the project, under names the app gives them.

use eventfull_feed::{EventItems, EventRef, FeedSample, LevelsBatch, RunTrack, Runs, RunsError, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Input, Late, Position, RunId};
use eventfull_feed_store::{OutputError, StoreOutput, StoreReader, StoreRuns, StoreSource};
use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use sw_analyses_api::PROGRAM_TRACKS_MAX;
use sw_capture::Tick;
use sw_capture::eventfull_store::describe::derived_dimensions;
use sw_jobs::program::ProgramJob;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::{ClockDefOwned, ClockKey, ClockNum, DescribeOwned, DimensionOwned, ItemNum, SeriesGrid, TrackDefOwned, TrackNum};

/// The runs of a job: those of the store, each track under the name [Named] gives it.
#[derive(Clone)]
pub(crate) struct ResultRuns {
    pub(crate) runs: StoreRuns,
    pub(crate) named: Arc<Named>,
}

/// How the tracks of a program are told from all others: by the input, the result lane, the program and what it says itself.
/// A program names no track of another producer, and none of another lane, whatever it sends.
///
/// A source has no input: its tracks are told by the source alone, so that its next recording goes onto the same ones.
pub(crate) struct Named {
    dimensions: Vec<DimensionOwned>,
    /// The key that the clock of a source gets, so that two recordings of it never share one.
    clock: Option<ClockKey>,
    written: Mutex<Written>,
}

/// What a program wrote so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Written {
    /// The first tick of an item and the last one.
    pub(crate) span: Option<(Tick, Tick)>,
    /// How many items.
    pub(crate) items: Count<Item, u64>,
}

impl Written {
    fn add(&mut self, (first, last): (Tick, Tick), items: Count<Item, u64>) {
        self.span = Some(self.span.map_or((first, last), |(from, to)| (from.min(first), to.max(last))));
        self.items = Count::new(self.items.get().saturating_add(items.get()));
    }
}

impl Named {
    /// The names of what `pipeline` of `program` makes for `job` of the track of the definition `input`.
    pub(crate) fn new(job: &ProgramJob, input: &TrackDefOwned, (program, pipeline): (&str, &str)) -> Self {
        let mut dimensions = derived_dimensions(input, job.producer, job.lane.0);
        for (name, value) in [("program", program), ("pipeline", pipeline)] {
            dimensions.push(DimensionOwned { name: name.to_owned(), value: value.to_owned() });
        }
        Self { dimensions, clock: None, written: Mutex::default() }
    }

    /// The names of what the source `pipeline` of `program` records on `clock`.
    pub(crate) fn of_source(clock: ClockKey, (program, pipeline): (&str, &str)) -> Self {
        let dimension = |(name, value): (&str, &str)| DimensionOwned { name: name.to_owned(), value: value.to_owned() };
        let dimensions = [("pipeline", pipeline), ("program", program)].map(dimension).to_vec();
        Self { dimensions, clock: Some(clock), written: Mutex::default() }
    }

    /// What was written so far.
    pub(crate) fn written(&self) -> Written {
        *self.written.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, span: (Tick, Tick), items: Count<Item, u64>) {
        self.written.lock().unwrap_or_else(PoisonError::into_inner).add(span, items);
    }

    /// The definition `def` of a program as the run gets it. What its items relate to is left out: a program names no
    /// track of the project.
    fn track(&self, def: &TrackDefOwned) -> TrackDefOwned {
        let own = def
            .dimensions
            .iter()
            .map(|own| DimensionOwned { name: format!("own.{}", own.name), value: own.value.clone() });
        let mut dimensions: Vec<DimensionOwned> = self.dimensions.iter().cloned().chain(own).collect();
        dimensions.sort_by(|one, other| one.name.cmp(&other.name));
        let mut named = TrackDefOwned { dimensions, owner: [0; 32], ..def.clone() };
        for relation in &mut named.relations {
            relation.target = None;
        }
        named
    }
}

/// Writes what a program sends into its run.
pub(crate) struct ResultWriter {
    output: StoreOutput,
    named: Arc<Named>,
    tracks: BTreeSet<TrackNum>,
    /// The clocks it defined.
    clocks: BTreeSet<ClockNum>,
}

/// Why a result cannot go on.
#[derive(Debug)]
pub(crate) enum WriteError {
    /// The run refused it, or there is no room.
    Output(OutputError),
    /// The program made more tracks than [PROGRAM_TRACKS_MAX].
    TooManyTracks,
    /// A source counts on more than one clock.
    TooManyClocks,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(error) => match error.source() {
                Some(cause) => write!(f, "{error}: {cause}"),
                None => error.fmt(f),
            },
            Self::TooManyTracks => write!(f, "it made more than {PROGRAM_TRACKS_MAX} tracks"),
            Self::TooManyClocks => f.write_str("it counts on more than one clock"),
        }
    }
}

impl Error for WriteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Output(error) => Some(error),
            Self::TooManyTracks | Self::TooManyClocks => None,
        }
    }
}

impl From<OutputError> for WriteError {
    fn from(error: OutputError) -> Self {
        Self::Output(error)
    }
}

impl WriteItems for ResultWriter {
    type Error = WriteError;

    fn poll_room(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), WriteError>> {
        self.output.poll_room(cx).map_err(WriteError::Output)
    }

    fn define(&mut self, definition: &DescribeOwned) -> Result<(), WriteError> {
        let def = match (definition, self.named.clock) {
            (DescribeOwned::Track(def), _) => def,
            (DescribeOwned::Clock(def), Some(key)) => {
                self.clocks.insert(def.number);
                if self.clocks.len() > 1 {
                    return Err(WriteError::TooManyClocks);
                }
                return Ok(self.output.define(&DescribeOwned::Clock(ClockDefOwned { key, ..def.clone() }))?);
            }
            _ => return Ok(self.output.define(definition)?),
        };
        self.tracks.insert(def.number);
        if self.tracks.len() > PROGRAM_TRACKS_MAX {
            return Err(WriteError::TooManyTracks);
        }
        Ok(self.output.define(&DescribeOwned::Track(self.named.track(def)))?)
    }

    fn restart(&mut self, track: TrackNum) -> Result<(), WriteError> {
        Ok(self.output.restart(track)?)
    }

    fn begin_track(&mut self, track: TrackNum, first_item: ItemNum) -> Result<ItemNum, WriteError> {
        Ok(self.output.begin_track(track, first_item)?)
    }

    fn push(&mut self, track: TrackNum, item: EventRef<'_>) -> Result<(), WriteError> {
        self.named.add((item.start, item.end), Count::new(1));
        Ok(self.output.push(track, item)?)
    }

    fn start_samples(&mut self, track: TrackNum, grid: SeriesGrid) -> Result<(), WriteError> {
        Ok(self.output.start_samples(track, grid)?)
    }

    fn push_flagged<T: FeedSample>(&mut self, track: TrackNum, values: &[T], flags: u32) -> Result<(), WriteError> {
        Ok(self.output.push_flagged(track, values, flags)?)
    }

    fn push_levels(&mut self, batch: &LevelsBatch) -> Result<(), WriteError> {
        let changes: u64 = batch.runs.iter().map(|run| run.changes.len() as u64).sum();
        self.named.add((batch.from, batch.to), Count::new(changes));
        Ok(self.output.push_levels(batch)?)
    }

    fn gap(&mut self, gap: Gap) -> Result<(), WriteError> {
        Ok(self.output.gap(gap)?)
    }

    fn mark(&mut self, track: TrackNum, until: Tick) -> Result<(), WriteError> {
        Ok(self.output.mark(track, until)?)
    }

    fn late(&mut self, late: Late) -> Result<(), WriteError> {
        Ok(self.output.late(late)?)
    }

    fn end(&mut self, track: TrackNum, how: &HowOwned) -> Result<(), WriteError> {
        Ok(self.output.end(track, how)?)
    }

    fn push_items(&mut self, track: TrackNum, items: &EventItems) -> Result<(), WriteError> {
        let ends = items.starts.iter().min().zip(items.ends.iter().max());
        if let Some((first, last)) = ends {
            let count = Count::new(u64::try_from(items.len()).unwrap_or(u64::MAX));
            self.named.add((Tick(*first), Tick(*last)), count);
        }
        Ok(self.output.push_items(track, items)?)
    }
}

impl Runs for ResultRuns {
    type Source = StoreSource;
    type Reader = StoreReader;
    type Writer = ResultWriter;

    fn tracks(&self) -> Result<Vec<RunTrack>, RunsError> {
        self.runs.tracks()
    }

    fn inputs(&self) -> Result<Vec<Input>, RunsError> {
        self.runs.inputs()
    }

    fn source(&self) -> Result<StoreSource, RunsError> {
        self.runs.source()
    }

    fn reader(&self) -> Result<StoreReader, RunsError> {
        self.runs.reader()
    }

    fn begin(&self) -> Result<(RunId, ResultWriter), RunsError> {
        let (run, output) = self.runs.begin()?;
        let named = Arc::clone(&self.named);
        let writer = ResultWriter { output, named, tracks: BTreeSet::new(), clocks: BTreeSet::new() };
        Ok((run, writer))
    }

    fn end(&self, writer: ResultWriter, how: &HowOwned) -> Result<(), RunsError> {
        self.runs.end(writer.output, how)
    }

    fn after(&self, done: &[Position]) -> Result<Self, RunsError> {
        Ok(Self { runs: self.runs.after(done)?, named: Arc::clone(&self.named) })
    }

    fn newest(&self) -> Result<Vec<(TrackNum, Tick)>, RunsError> {
        self.runs.newest()
    }

    /// Nothing: the session drops each run that does not show, and hides none.
    fn take_back(&self, _: RunId) -> Result<(), RunsError> {
        Ok(())
    }
}

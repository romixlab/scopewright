//! What a program writes: tracks of a run of the project, under names the app gives them.

use eventfull_feed::{EventItems, EventRef, FeedSample, RunTrack, Runs, RunsError, WriteItems};
use eventfull_feed_api::{Gap, HowOwned, Input, Late, Position, RunId};
use eventfull_feed_store::{OutputError, StoreOutput, StoreReader, StoreRuns, StoreSource};
use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::task::{Context, Poll};
use sw_capture::Tick;
use sw_capture::eventfull_store::describe::derived_dimensions;
use sw_jobs::program::ProgramJob;
use sw_session_api::PROGRAM_TRACKS_MAX;
use ww_tape::{DescribeOwned, DimensionOwned, ItemNum, SeriesGrid, TrackDefOwned, TrackNum};

/// The runs of a job: those of the store, each track under the name [Named] gives it.
#[derive(Clone)]
pub(crate) struct ResultRuns {
    pub(crate) runs: StoreRuns,
    pub(crate) named: Arc<Named>,
}

/// How the tracks of a program are told from all others: by the input, the result lane, the program and what it says itself.
/// A program names no track of another producer, and none of another lane, whatever it sends.
pub(crate) struct Named {
    dimensions: Vec<DimensionOwned>,
}

impl Named {
    /// The names of what `pipeline` of `program` makes for `job` of the track of the definition `input`.
    pub(crate) fn new(job: &ProgramJob, input: &TrackDefOwned, (program, pipeline): (&str, &str)) -> Self {
        let mut dimensions = derived_dimensions(input, job.producer, job.lane.0);
        for (name, value) in [("program", program), ("pipeline", pipeline)] {
            dimensions.push(DimensionOwned { name: name.to_owned(), value: value.to_owned() });
        }
        Self { dimensions }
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
}

/// Why a result cannot go on.
#[derive(Debug)]
pub(crate) enum WriteError {
    /// The run refused it, or there is no room.
    Output(OutputError),
    /// The program made more tracks than [PROGRAM_TRACKS_MAX].
    TooManyTracks,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(error) => match error.source() {
                Some(cause) => write!(f, "{error}: {cause}"),
                None => error.fmt(f),
            },
            Self::TooManyTracks => write!(f, "it made more than {PROGRAM_TRACKS_MAX} tracks"),
        }
    }
}

impl Error for WriteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Output(error) => Some(error),
            Self::TooManyTracks => None,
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
        let DescribeOwned::Track(def) = definition else {
            return Ok(self.output.define(definition)?);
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
        Ok(self.output.push(track, item)?)
    }

    fn start_samples(&mut self, track: TrackNum, grid: SeriesGrid) -> Result<(), WriteError> {
        Ok(self.output.start_samples(track, grid)?)
    }

    fn push_flagged<T: FeedSample>(&mut self, track: TrackNum, values: &[T], flags: u32) -> Result<(), WriteError> {
        Ok(self.output.push_flagged(track, values, flags)?)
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
        Ok((run, ResultWriter { output, named, tracks: BTreeSet::new() }))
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

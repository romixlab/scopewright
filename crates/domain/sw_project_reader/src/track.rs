//! One track of a run: what it is, and the reads of a span of it.

use crate::notes::Note;
use crate::overview::{self, Overview};
use crate::project::Shared;
use crate::{Events, NoteKind, ProjectError, Run, Samples, Span, events, samples};
use eventfull_store::describe::is_grid;
use std::sync::{Arc, OnceLock};
use sw_api_types::{RunId, TrackId};
use sw_capture::{ClockKey, ClockPlace, Tick, TickSpan};
use sw_reader::{SampleReader, is_numbers, unit_of};
use ww_si::Nanos;
use ww_tape::{TrackDefOwned, TrackKindOwned};

/// What a track holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    /// Numbers at a fixed rate.
    Samples,
    /// Events, each at its time.
    Events,
    /// Lines of cells over time, such as a spectrogram: no read gives them yet.
    Grid,
}

/// A track of a run.
#[derive(Clone)]
pub struct Track {
    pub(crate) run: Run,
    pub(crate) def: Arc<TrackDefOwned>,
    pub(crate) id: TrackId,
    name: String,
    /// The key of the clock its times count, as the project names it.
    clock: Option<ClockKey>,
    /// The index of its samples, read by the first read of them.
    reader: Arc<OnceLock<Arc<SampleReader>>>,
}

impl core::fmt::Debug for Track {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Track").field("name", &self.name).field("id", &self.id).finish_non_exhaustive()
    }
}

impl Track {
    pub(crate) fn new(run: Run, (id, def): (TrackId, &TrackDefOwned), name: String, clock: Option<ClockKey>) -> Self {
        Self {
            run,
            def: Arc::new(def.clone()),
            id,
            name,
            clock,
            reader: Arc::default(),
        }
    }

    /// Its name, as its lane on the timeline has it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The names and values that tell it from the other tracks of its label: its device, its bus.
    pub fn dimensions(&self) -> impl Iterator<Item = (&str, &str)> {
        self.def.dimensions.iter().map(|dimension| (dimension.name.as_str(), dimension.value.as_str()))
    }

    /// Its id, the same in every run it was recorded in.
    pub fn id(&self) -> TrackId {
        self.id
    }

    /// The run it is of.
    pub fn run(&self) -> &Run {
        &self.run
    }

    /// What it holds.
    pub fn kind(&self) -> TrackKind {
        match &self.def.kind {
            _ if is_grid(&self.def) => TrackKind::Grid,
            TrackKindOwned::Series(_) if is_numbers(&self.def) => TrackKind::Samples,
            TrackKindOwned::Series(_) => TrackKind::Grid,
            _ => TrackKind::Events,
        }
    }

    /// The symbol of the unit of its samples; empty for none, and for events.
    pub fn unit(&self) -> String {
        unit_of(&self.def)
    }

    /// The samples of `span`: all of `lanes`, as [Self::lanes] numbers them, or of every lane without any. No sample is
    /// read yet, only where they lie.
    ///
    /// # Errors
    ///
    /// [ProjectError] for a track of anything else, a span the run does not hold yet, or a file that does not read.
    pub fn samples(&self, span: Span, lanes: Option<&[usize]>) -> Result<Samples, ProjectError> {
        samples::lay_out(self, span, lanes)
    }

    /// The least and the greatest sample of each of at most `points` parts of `span`, from the summaries the project
    /// keeps; samples are read only where it keeps none.
    ///
    /// # Errors
    ///
    /// As [Self::samples], and [ProjectError::TooMuch] past [crate::POINTS_MAX].
    pub fn overview(&self, span: Span, points: usize) -> Result<Overview, ProjectError> {
        overview::read(&self.samples(span, None)?, points)
    }

    /// The events that start in `span`, as columns.
    ///
    /// # Errors
    ///
    /// [ProjectError] for a track of samples, more than [crate::EVENTS_MAX] of them, a span the run does not hold yet, or
    /// a file that does not read.
    pub fn events(&self, span: Span) -> Result<Events, ProjectError> {
        events::read(self, span)
    }

    /// The names of the numbers a sample has: of its channels, each part of a pair by its own.
    ///
    /// # Errors
    ///
    /// As [Self::samples].
    pub fn lanes(&self) -> Result<Vec<String>, ProjectError> {
        let reader = self.reader()?;
        Ok(samples::lane_names(&reader))
    }

    /// The samples a second, as a fraction in lowest terms.
    ///
    /// # Errors
    ///
    /// As [Self::samples].
    pub fn rate(&self) -> Result<(u64, u64), ProjectError> {
        let reader = self.reader()?;
        samples::rate(&reader)
    }

    /// The type of its samples as recorded, and the numbers a sample has.
    ///
    /// # Errors
    ///
    /// As [Self::samples].
    pub fn scalar(&self) -> Result<ww_tape::samples::Scalar, ProjectError> {
        Ok(self.reader()?.scalar())
    }

    pub(crate) fn reader(&self) -> Result<Arc<SampleReader>, ProjectError> {
        if let Some(reader) = self.reader.get() {
            return Ok(Arc::clone(reader));
        }
        if self.kind() != TrackKind::Samples {
            return Err(ProjectError::Refused(format!("the track {:?} holds no samples: read its events", self.name)));
        }
        let opened = Arc::new(SampleReader::open(self.shared().store(), self.run.id(), self.id)?);
        Ok(Arc::clone(self.reader.get_or_init(|| opened)))
    }

    /// Where its clock sits on the clock of the project's runs. A clock that stands nowhere there keeps its
    /// own times.
    ///
    /// # Errors
    ///
    /// [ProjectError::Damaged] when its run does not define its clock, [ProjectError::Refused] when that does not count
    /// nanoseconds.
    pub(crate) fn clock_place(&self) -> Result<ClockPlace, ProjectError> {
        let name = &self.name;
        let described = self.shared().store().described(self.run.id())?;
        let clock = described.clocks.get(&self.def.clock.0.0);
        let clock = clock.ok_or_else(|| ProjectError::Damaged(format!("the clock of the track {name:?} is not in its run")))?;
        let counts_nanos = clock.ticks_per_second().is_some_and(|rate| rate.parts() == (1_000_000_000, 1));
        // TODO(FILE-38): S7 reads a track of another step
        if !counts_nanos {
            return Err(ProjectError::Refused(format!("the times of the track {name:?} are no nanoseconds")));
        }
        Ok(self.clock.and_then(|clock| self.shared().placement.place(clock)).unwrap_or(ClockPlace::SESSION))
    }

    /// Where it lies in time: its [Self::clock_place] and where its run starts.
    ///
    /// # Errors
    ///
    /// As [Self::clock_place], and when the first items of the run do not read.
    pub(crate) fn place(&self) -> Result<(ClockPlace, Tick), ProjectError> {
        Ok((self.clock_place()?, self.run.origin()?))
    }

    /// Whether the run may still get more of it, or its writer went away.
    pub(crate) fn is_open(&self) -> bool {
        self.run.is_open()
    }

    /// Checks a read of `span` of an unfinished run, which holds the track up to `held` on the time of the runs: the
    /// note of a read without an end, none for one that ends before.
    ///
    /// # Errors
    ///
    /// [ProjectError::Unfinished] when it ends past what the run holds.
    pub(crate) fn unfinished(&self, span: Span, held: Option<Tick>, origin: Tick) -> Result<Option<Note>, ProjectError> {
        if !self.is_open() {
            return Ok(None);
        }
        let held = held.map_or(0, |held| held.0.saturating_sub(origin.0));
        let up_to = crate::notes::readable(Nanos::new(held));
        let name = &self.name;
        match span.stop.map(Nanos::get) {
            Some(stop) if stop > held => Err(ProjectError::Unfinished(format!(
                "the run is not finished: the file holds {name:?} up to {up_to}. Leave the stop out for all of it"
            ))),
            Some(_) => Ok(None),
            None => Ok(Some(Note::new(
                NoteKind::Unfinished,
                format!("the run is not finished: {name:?} is read up to {up_to}"),
            ))),
        }
    }

    /// When its first sample or event is; none without any.
    pub(crate) fn first(&self) -> Result<Option<Tick>, ProjectError> {
        match self.kind() {
            TrackKind::Samples => {
                let every = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).unwrap_or(TickSpan::instant(Tick(0)));
                Ok(self.reader()?.pieces(every, self.clock_place()?)?.first().map(|piece| piece.start))
            }
            TrackKind::Events => events::first(self),
            TrackKind::Grid => Ok(None),
        }
    }

    pub(crate) fn shared(&self) -> &Shared {
        &self.run.shared
    }

    pub(crate) fn key(&self) -> (RunId, TrackId) {
        (self.run.id(), self.id)
    }
}

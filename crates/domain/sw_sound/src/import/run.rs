//! The runs of one import of a sound.

use super::fault::{Halted, ImportFault, Shared};
use super::found::FoundSound;
use super::room::may_write;
use super::writer::{SoundWriter, Wanted};
use crate::write::{FILE, LABEL, span_of};
use crate::{SAMPLES_MAX, SoundError, Stored};
use eventfull_core::{RunId, RunRecordOwned, TrackId};
use eventfull_feed::RunsError;
use eventfull_feed_api::HowOwned;
use eventfull_feed_store::StoreRecordings;
use eventfull_reader_api::{BeginError, FoundClockOwned, JobEnd, RecordingOwned, RecordingSink};
use eventfull_sound::AudioInfo;
use eventfull_store::describe::{clock_to_tape, track_def_id};
use eventfull_store::{RunOptions, Store};
use eventfull_time::{Clock, ClockDefOwned, Tick, TickSpan};
use std::sync::{Arc, Mutex, PoisonError};
use sw_capture::SeriesTrack;
use ww_si::units::Sample;
use ww_si::{Bytes, Count};
use ww_tape::{TrackDefOwned, TrackNum};

/// The run a sound goes on, as the session prepares it.
#[derive(Debug, Clone)]
pub struct NewRun {
    /// Its record: what made it, and what the file says of itself.
    pub record: RunRecordOwned,
    /// How the store keeps it, its nonce among them.
    pub options: RunOptions,
    /// Its clock, whose tick 0 is the first sample.
    pub clock: Clock,
    /// The name of its track: its file's, or that of the earlier file whose track it joins.
    pub name: String,
    /// How its track stores a sample.
    pub stored: Stored,
}

/// A run of an import that came whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The run.
    pub run: RunId,
    /// The track that holds the samples.
    pub track: TrackId,
    /// Where they stand on the run's clock: from the first to just after the last.
    pub span: TickSpan,
    /// How many they are, each with every channel.
    pub samples: Count<Sample, u64>,
}

/// The record and options for the run that begins next.
type Next = Arc<Mutex<Option<(RunRecordOwned, RunOptions)>>>;

/// Takes one sound in from a reader of files, and writes copies of the runs that a wider file widens (FILE-10).
///
/// Nothing shows its runs until the session does (FILE-2); where the reader does not end well, they are taken back.
pub struct SoundImport {
    runs: StoreRecordings,
    next: Next,
    shared: Arc<Shared>,
    /// The sound that is due, until its run began.
    due: Option<(FoundSound, NewRun)>,
    /// The run under way.
    begun: Option<(RunId, TrackId, AudioInfo)>,
    written: Vec<Written>,
}

impl SoundImport {
    /// An import into `store` whose runs carry `name`, a name no other import has. `free` says how many bytes the disk
    /// still has for it, `None` where nobody knows.
    pub fn new(store: Arc<Store>, name: &str, free: impl Fn() -> Option<Bytes<u64>> + Send + Sync + 'static) -> Self {
        let next = Next::default();
        let given = Arc::clone(&next);
        let begin = move |_: &RecordingOwned| {
            let given = given.lock().unwrap_or_else(PoisonError::into_inner).take();
            given.ok_or_else(|| BeginError::Refused { reason: "The file has more than one recording.".to_owned() })
        };
        Self {
            runs: StoreRecordings::new(store, name, begin).with_room(may_write(free)),
            next,
            shared: Arc::default(),
            due: None,
            begun: None,
            written: Vec::new(),
        }
    }

    /// Has the reader's next recording, `found`, go on `run`.
    ///
    /// # Panics
    ///
    /// The run stores samples as a type that does not hold those of `found` exactly ([Stored::holding], FILE-10).
    pub fn expect(&mut self, found: FoundSound, run: NewRun) {
        assert_holds(found.stored, run.stored);
        self.due = Some((found, run));
    }

    /// The samples written so far on all its runs, each with every channel.
    pub fn progress(&self) -> impl Fn() -> Count<Sample, u64> + Send + Sync + 'static {
        let shared = Arc::clone(&self.shared);
        move || shared.written()
    }

    /// Why the import itself stopped, which the reader's error tells only as [Halted]; `None` where it did not.
    pub fn fault(&self) -> Option<ImportFault> {
        self.shared.take_fault()
    }

    /// The runs that came whole, in the order they were written.
    pub fn written(&self) -> &[Written] {
        &self.written
    }

    /// Takes every run of the import back, as after an error of the app's own.
    ///
    /// # Errors
    ///
    /// [ImportFault::Runs] where the store refuses it.
    pub fn take_back(&mut self) -> Result<(), ImportFault> {
        self.written.clear();
        self.runs.close(JobEnd::Cancelled).map_err(ImportFault::Runs)
    }

    /// Begins `run` for `recording`, whose one track is `track` on `clock`, for sound of `info` stored as `from`.
    pub(super) fn begin_run(
        &mut self,
        recording: &RecordingOwned,
        (info, from): (AudioInfo, Stored),
        (track, clock): (TrackNum, ww_tape::ClockNum),
        run: NewRun,
    ) -> Result<(eventfull_feed_api::RunId, SoundWriter), BeginError> {
        let failed = |why: &'static str| BeginError::Failed(RunsError(Box::new(ImportFault::Other(why))));
        let def = def_of(info, (track, clock), &run);
        let id = track_def_id(&def);
        let found_clock = ClockDefOwned::try_from(&run.clock).map_err(|error| BeginError::Failed(RunsError(Box::new(error))))?;
        let mut ours = recording.clone();
        ours.bundles.clear();
        ours.clocks = vec![FoundClockOwned { number: clock, clock: found_clock }];
        ours.tracks.first_mut().ok_or_else(|| failed("a recording without a track"))?.def = def.clone();
        let wanted = Wanted {
            clock: clock_to_tape(clock.get(), &run.clock),
            def,
            stored: (from, run.stored),
            channels: usize::from(info.channels.get()),
        };
        *self.next.lock().unwrap_or_else(PoisonError::into_inner) = Some((run.record, run.options));
        let (feed, output) = self.runs.begin(&ours, &[track])?;
        let begun = self.runs.stored().last().ok_or_else(|| failed("a recording that did not begin"))?.run;
        self.begun = Some((begun, id, info));
        Ok((feed, SoundWriter::new(output, wanted, Arc::clone(&self.shared))))
    }

    /// Ends the run under way, written by `writer`.
    pub(super) fn end_run(&mut self, writer: SoundWriter, how: &HowOwned) -> Result<(), RunsError> {
        let (output, samples) = writer.into_output();
        self.runs.end(output, how)?;
        let Some((run, track, info)) = self.begun.take() else {
            return Ok(());
        };
        if matches!(how, HowOwned::Finished) {
            let samples = Count::new(samples);
            let span = span_of(info, Tick(0), samples).map_err(|error| RunsError(Box::new(error)))?;
            self.written.push(Written { run, track, span, samples });
        }
        Ok(())
    }

    pub(super) fn halted(&self, error: ImportFault) -> Halted {
        self.shared.halt(error)
    }
}

/// Fails for samples stored as `from` that `to` does not hold exactly.
pub(super) fn assert_holds(from: Stored, to: Stored) {
    assert!(from.holding(to) == to, "{from:?} samples would lose bits stored as {to:?}");
}

/// The track of `run` for sound of `info`, under the numbers `track` and `clock`.
pub(super) fn def_of(info: AudioInfo, (track, clock): (TrackNum, ww_tape::ClockNum), run: &NewRun) -> TrackDefOwned {
    let (element, scale) = run.stored.layout();
    let dimensions = [(FILE, run.name.as_str())];
    let shape = SeriesTrack {
        label: LABEL,
        dimensions: &dimensions,
        channels: info.channels,
        element,
        rate: info.rate,
        scale,
    };
    let ticks_per_second = run.clock.ticks_per_second().expect("the clock of a file counts time");
    shape.def(track.get(), clock.get(), ticks_per_second)
}

impl RecordingSink for SoundImport {
    type Writer = SoundWriter;

    fn begin(&mut self, recording: &RecordingOwned, _: &[TrackNum]) -> Result<(eventfull_feed_api::RunId, SoundWriter), BeginError> {
        let refused = |reason: String| BeginError::Refused { reason };
        let Some((found, run)) = self.due.take() else {
            return Err(refused("The file has more than one recording.".to_owned()));
        };
        if found.recording != *recording {
            return Err(refused("The file changed while it was read.".to_owned()));
        }
        if found.samples().is_some_and(|samples| samples > SAMPLES_MAX) {
            return Err(refused(SoundError::TooLong { max: SAMPLES_MAX }.to_string()));
        }
        self.begin_run(recording, (found.info(), found.stored), (found.track, found.clock), run)
    }

    fn end(&mut self, writer: SoundWriter, how: &HowOwned) -> Result<(), RunsError> {
        self.end_run(writer, how)
    }

    fn close(&mut self, over: JobEnd<'_>) -> Result<(), RunsError> {
        if !over.is_done() {
            self.written.clear();
        }
        self.runs.close(over)
    }
}

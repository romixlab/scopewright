//! Copies of the runs that a wider file widens (FILE-10), written as part of the import that needs them.

use super::fault::{Halted, ImportFault};
use super::run::{NewRun, SoundImport, assert_holds, def_of};
use super::writer::SoundWriter;
use crate::track::StoredBlocks;
use crate::widen::{Blocks, Value};
use crate::{SoundError, Stored, TrackSound};
use core::ops::ControlFlow;
use eventfull_feed::FeedSample;
use eventfull_feed_api::HowOwned;
use eventfull_reader_api::{BeginError, FoundClockOwned, FoundTrackOwned, RecordingOwned};
use eventfull_sound::SoundRead as _;
use eventfull_time::ClockDefOwned;
use ww_tape::{ClockNum, TrackNum};

/// The one track and the one clock of a copy.
const TRACK: TrackNum = TrackNum::new(1);
const CLOCK: ClockNum = ClockNum::new(1);

impl SoundImport {
    /// Writes the samples of `sound`, the track of another run, on `run`, its first sample at tick 0 of the run's clock,
    /// stored as `run` says: every sample is kept, and one the store lacks is 0. It asks `go_on` after each block.
    ///
    /// # Errors
    ///
    /// [ImportFault::Sound] with [SoundError::Stopped] when `go_on` broke, or where the store refuses a read; the others
    /// where it refuses the run. What was written of it is taken back with the import.
    ///
    /// # Panics
    ///
    /// `run` stores samples as a type that does not hold those of `sound` exactly ([Stored::holding]).
    pub fn copy(&mut self, sound: &TrackSound, run: NewRun, go_on: &mut dyn FnMut() -> ControlFlow<()>) -> Result<(), ImportFault> {
        assert_holds(sound.stored(), run.stored);
        let recording = recording_of(sound, &run)?;
        let begun = self.begin_run(&recording, (*sound.info(), sound.stored()), (TRACK, CLOCK), run);
        let (_, mut writer) = begun.map_err(|error| match error {
            BeginError::Failed(error) => ImportFault::Runs(error),
            BeginError::Refused { .. } => ImportFault::Other("a copy that no run takes"),
        })?;
        let poured = pour(self, sound, &mut writer, go_on);
        let how = if poured.is_ok() { HowOwned::Finished } else { HowOwned::Cancelled };
        // the first error is the one to tell
        let ended = self.end_run(writer, &how).map_err(ImportFault::Runs);
        match poured {
            Ok(()) => ended,
            Err(Halted) => Err(self.fault().unwrap_or(ImportFault::Other("no reason"))),
        }
    }
}

/// The recording that a copy of `sound` onto `run` is.
fn recording_of(sound: &TrackSound, run: &NewRun) -> Result<RecordingOwned, ImportFault> {
    let clock = ClockDefOwned::try_from(&run.clock).map_err(|_unencodable| ImportFault::Other("a clock that no run has"))?;
    let track = FoundTrackOwned { def: def_of(*sound.info(), (TRACK, CLOCK), run), amount: None };
    Ok(RecordingOwned {
        name: run.name.clone(),
        conditions: Vec::new(),
        start: None,
        about: None,
        clocks: vec![FoundClockOwned { number: CLOCK, clock }],
        bundles: Vec::new(),
        tracks: vec![track],
    })
}

/// Writes every sample of `sound` by `writer`.
fn pour(
    import: &SoundImport,
    sound: &TrackSound,
    writer: &mut SoundWriter,
    go_on: &mut dyn FnMut() -> ControlFlow<()>,
) -> Result<(), Halted> {
    writer.begin()?;
    let mut blocks = sound.blocks().map_err(|error| import.halted(error.into()))?;
    let copied = match sound.stored() {
        Stored::I16 => pump::<i16>(import, &mut blocks, writer, go_on),
        Stored::I32 => pump::<i32>(import, &mut blocks, writer, go_on),
        Stored::F32 => pump::<f32>(import, &mut blocks, writer, go_on),
        Stored::F64 => pump::<f64>(import, &mut blocks, writer, go_on),
    };
    copied?;
    writer.end_track(&HowOwned::Finished)
}

fn pump<T: Value + FeedSample>(
    import: &SoundImport,
    blocks: &mut StoredBlocks,
    writer: &mut SoundWriter,
    go_on: &mut dyn FnMut() -> ControlFlow<()>,
) -> Result<(), Halted> {
    let halted = |error: SoundError| import.halted(error.into());
    let mut block: Vec<T> = Vec::new();
    while let Some(first) = blocks.next_block(&mut block).map_err(halted)? {
        writer.take(first, &block)?;
        if go_on().is_break() {
            return Err(halted(SoundError::Stopped));
        }
    }
    Ok(())
}

//! A recording: the device streams it writes on a run of a tape, each on a track of its own.

use crate::run::RunKind;
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use sw_api_types::{SessionTime, TapeRun, TrackId};
use sw_capture::{DeviceSource, Input, Now, OpenStream, Recorder, RecorderTask};

/// The track of a device stream on a run.
#[derive(Clone, Debug)]
pub struct DeviceTrack {
    /// The track.
    pub id: TrackId,
    /// The stream it was recorded from.
    pub source: DeviceSource,
}

impl Tapes {
    /// Starts recording `streams` at `start`. On the gathering tape it continues on the bench run when acts opened
    /// one, else it opens a run there; a tape of its own closes the bench run and opens a new tape. Each item is
    /// placed at the time its device took it, where the device's clock is known, else at the time it arrives, by
    /// `now`. The caller runs the future, which writes the items until the recording stops.
    ///
    /// # Errors
    ///
    /// [TapeError::Recording] while a recording runs, [TapeError::TooMany] or [TapeError::Full] when there is no room
    /// for the run, [TapeError::Capture] when the store refuses the run or a track. No run is left behind then.
    ///
    /// # Panics
    ///
    /// When the run it opened is on no tape, which the session never lets happen.
    pub fn start_recording(
        &mut self,
        start: SessionTime,
        joins: Joins,
        streams: Vec<OpenStream>,
        now: Now,
    ) -> Result<(TapeRun, RecorderTask), TapeError> {
        if self.recording().is_some() {
            return Err(TapeError::Recording);
        }
        let bench = self.current;
        let (placed, opened) = match (&joins, bench) {
            (Joins::Gathering, Some(run)) => (self.tape_run(run).expect("the current run is on a tape"), false),
            _ => (self.open_run(joins, RunKind::Recording, start)?, true),
        };
        let run = self.run_mut(placed.run);
        let mut tracks = Vec::with_capacity(streams.len());
        let mut inputs = Vec::with_capacity(streams.len());
        let capture = run.capture.as_mut().expect("the current run is written");
        for OpenStream { source, items, clock } in streams {
            match capture.add_device(&source) {
                Ok((track, writer)) => {
                    let name = format!("{} {}", source.role, source.stream.name);
                    let (stamp, extent, entries) = (source.stamp(), source.extent.clone(), source.timed_entries());
                    inputs.push(Input { name, items, writer, clock, stamp, extent, entries });
                    tracks.push(DeviceTrack { id: track, source });
                }
                Err(error) => {
                    drop(inputs);
                    if opened {
                        self.drop_run(placed.run)?;
                    }
                    return Err(TapeError::Capture(error));
                }
            }
        }
        let (recorder, work) = Recorder::new(inputs, now);
        run.devices.retain(|before| !tracks.iter().any(|track| track.id == before.id));
        run.devices.extend(tracks);
        run.recorder = Some(recorder);
        if let Some(bench) = bench.filter(|_| opened) {
            self.close_run(bench, start)?;
        }
        self.current = Some(placed.run);
        self.recording = Some(start);
        self.moved.recording = true;
        Ok((placed, work))
    }
}

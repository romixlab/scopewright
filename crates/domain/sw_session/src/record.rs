//! A recording: the device streams it writes on the current tape, each on a track of its own.

use crate::tape_error::TapeError;
use crate::tapes::{TapeKind, Tapes};
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_capture::{DeviceSource, Input, Now, OpenStream, Recorder, RecorderTask};
use ww_api::prelude::MaxLen;

/// The track of a device stream on a tape.
#[derive(Clone, Debug)]
pub struct DeviceTrack {
    /// The track.
    pub id: TrackId,
    /// The stream it was recorded from.
    pub source: DeviceSource,
}

impl Tapes {
    /// Starts recording `streams` at `start`: on the bench tape when acts opened one, else on a new tape, named `name`
    /// when given. Each item is placed at the time its device took it, where the device's clock is known, else at the time
    /// it arrives, by `now`. The caller runs the future, which writes the
    /// items until the recording stops.
    ///
    /// # Errors
    ///
    /// [TapeError::Recording] while a recording runs, [TapeError::TooMany] when a new tape is needed and the session
    /// holds [TAPES_MAX](crate::TAPES_MAX), [TapeError::Capture] when the store refuses the tape or a track. No tape
    /// is left behind then.
    pub fn start_recording(
        &mut self,
        start: SessionTime,
        name: Option<MaxLen<String, TAPE_NAME_MAX>>,
        streams: Vec<OpenStream>,
        now: Now,
    ) -> Result<(TapeId, RecorderTask), TapeError> {
        if self.recording().is_some() {
            return Err(TapeError::Recording);
        }
        let (at, opened) = match self.current {
            Some(at) => (at, false),
            None => (self.open(TapeKind::Recording, start)?, true),
        };
        let tape = self.tape_mut(at);
        let id = tape.id();
        let mut tracks = Vec::with_capacity(streams.len());
        let mut inputs = Vec::with_capacity(streams.len());
        let capture = tape.capture.as_mut().expect("the current tape's run is written");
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
                        self.remove(id)?;
                    }
                    return Err(TapeError::Capture(error));
                }
            }
        }
        let named = name.is_some();
        if let Some(name) = name {
            tape.name = name;
        }
        let (recorder, work) = Recorder::new(inputs, now);
        tape.devices.retain(|before| !tracks.iter().any(|track| track.id == before.id));
        tape.devices.extend(tracks);
        tape.recorder = Some(recorder);
        self.recording = Some(start);
        self.moved.recording = true;
        self.moved.tapes |= named;
        Ok((id, work))
    }
}

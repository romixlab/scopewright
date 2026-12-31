//! The I2C tracks of a run: a span per transaction the session made on a bus, from the call to its answer, on a
//! track per bus (I2C-2). The calls come from the session's own sends, so the track holds what the app did to the
//! bus, whoever asked.

use crate::tape_error::{TapeError, TrackError};
use crate::tapes::Tapes;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::{EventsWriter, StoreError};
use sw_capture::{Capture, EventsTrack, Tick, TrackHints};
use sw_items::i2c::{BUS_DIMENSION, DEVICE_DIMENSION, I2C_CALL_PATH, I2C_LABEL, I2cCallOwned};
use sw_items::{ITEMS_VERSION, WIRE};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned;

/// Most buses with a track on one run; a call on one more is not written.
pub(crate) const BUS_TRACKS_MAX: usize = 64;

/// A transaction could not be written on its bus's track.
#[derive(Debug)]
pub enum BusError {
    /// The run has a track for `max` buses, the most it may.
    TooManyBuses {
        /// The most tracks allowed.
        max: usize,
    },
    /// The transaction does not encode as an item.
    Encode(ww_api::shrink_wrap::Error),
    /// The store refused the track or the item.
    Capture(sw_capture::CaptureError),
}

impl core::fmt::Display for BusError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BusError::TooManyBuses { max } => write!(f, "the run has a track for {max} buses, the most it may"),
            BusError::Encode(_) => f.write_str("the transaction does not encode as an item"),
            BusError::Capture(_) => f.write_str("the store refused the transaction"),
        }
    }
}

impl core::error::Error for BusError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            BusError::TooManyBuses { .. } | BusError::Encode(_) => None,
            BusError::Capture(e) => Some(e),
        }
    }
}

/// One bus's track.
struct BusTrack {
    track: TrackId,
    /// The device's role: "pw0".
    device: String,
    /// The bus's path on the device: "i2c\[0\]".
    bus: String,
    /// Its writer; none once the run is closed.
    writer: Option<EventsWriter>,
}

/// The I2C tracks of one run, a track per bus.
#[derive(Default)]
pub struct BusTracks {
    tracks: Vec<BusTrack>,
}

impl core::fmt::Debug for BusTracks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BusTracks").field("tracks", &self.tracks.len()).finish()
    }
}

impl BusTracks {
    /// Lets go of the tracks' writers, so that the run can close; the tracks stay listed.
    pub(crate) fn close(&mut self) {
        for track in &mut self.tracks {
            track.writer = None;
        }
    }

    /// Seals each track's open chunk, so that its calls are in the store's files while the run goes on.
    pub(crate) fn seal(&mut self) -> Result<(), StoreError> {
        self.tracks.iter_mut().filter_map(|track| track.writer.as_mut()).try_for_each(EventsWriter::seal)
    }

    /// Writes `call` on the bus `bus` of the device of role `device` as a span of `capture`, adding the bus's track at
    /// its first call. Returns the track.
    ///
    /// # Errors
    ///
    /// [BusError] when the track cannot be added or the item cannot be written.
    pub(crate) fn push(&mut self, capture: &mut Capture, call: &I2cCallOwned, (device, bus): (&str, &str)) -> Result<TrackId, BusError> {
        let payload = call.to_ww_bytes_owned().map_err(BusError::Encode)?;
        let at = match self.tracks.iter().position(|kept| kept.device == device && kept.bus == bus) {
            Some(at) => at,
            None => self.add(capture, device, bus)?,
        };
        let kept = self.tracks.get_mut(at).expect("the position of a track in the list");
        let writer = kept.writer.as_mut().expect("a run's tracks are written while it is");
        let (start, end) = (Tick(call.start.get()), Tick(call.end.get()));
        writer.push(start, end.max(start), 0, &payload).map_err(|e| BusError::Capture(e.into()))?;
        Ok(kept.track)
    }

    fn add(&mut self, capture: &mut Capture, device: &str, bus: &str) -> Result<usize, BusError> {
        if self.tracks.len() >= BUS_TRACKS_MAX {
            return Err(BusError::TooManyBuses { max: BUS_TRACKS_MAX });
        }
        let shape = EventsTrack {
            label: I2C_LABEL,
            dimensions: &[(BUS_DIMENSION, bus), (DEVICE_DIMENSION, device)],
            item_crate: ITEMS_VERSION,
            item_path: I2C_CALL_PATH,
            item_wire: WIRE,
            spans: true,
        };
        let (track, writer) = capture.add_events(&shape, TrackHints::default()).map_err(BusError::Capture)?;
        self.tracks.push(BusTrack {
            track,
            device: device.to_owned(),
            bus: bus.to_owned(),
            writer: Some(writer),
        });
        Ok(self.tracks.len() - 1)
    }

    /// Each bus's track, with the device's role and the bus's path.
    pub fn tracks(&self) -> impl Iterator<Item = (TrackId, &str, &str)> {
        self.tracks.iter().map(|kept| (kept.track, kept.device.as_str(), kept.bus.as_str()))
    }
}

impl Tapes {
    /// Writes `call` on the track of the bus `bus` of the device of role `device` on the current run, opening a bench
    /// run when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench run cannot be opened or the call cannot be written.
    pub fn record_i2c(&mut self, call: &I2cCallOwned, device: &str, bus: &str) -> Result<TrackRef, TapeError> {
        let at = self.bench_run(sw_api_types::SessionTime::new(call.start))?;
        let run = self.run_mut(at.run);
        let capture = run.capture.as_mut().expect("the current run is written");
        let track = run.buses.push(capture, call, (device, bus)).map_err(|e| TapeError::Track(TrackError::Bus(e)))?;
        Ok(TrackRef { run: at.run, track })
    }
}

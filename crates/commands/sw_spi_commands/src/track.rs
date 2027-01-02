//! The transfers of a watched bus on a run of their own (SPI-2).
//!
//! The run counts on a clock of its own from its first transfer, as a sound card's take does (DEV-19). It shows from there
//! on with no end while it is written, and joins the gathering tape once the watch is over.

use crate::failure::Failure;
use crate::place::Placed;
use std::sync::Arc;
use sw_api_types::{SourceRefOwned, TrackRef};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, CaptureError, Captures, ClockKey, EventsTrack, FactRef, Tick, TickSpan, TrackHints, TrackId};
use sw_items::i2c::{BUS_DIMENSION, DEVICE_DIMENSION};
use sw_items::spi::{SPI_LABEL, SPI_TRANSFER_PATH, SpiTransferOwned};
use sw_items::{ITEMS_VERSION, WIRE};
use sw_recording::RecordedSession;
use sw_session::{Joins, Recorded};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

/// The lane of a bus while it is watched.
pub(crate) struct Track {
    captures: Captures,
    clock: ClockKey,
    /// The session's tick at the clock's 0: where the first transfer began.
    zero: Tick,
    run: Run,
    /// Where the track ends so far, on its clock.
    end: Tick,
}

/// The run being written.
struct Run {
    capture: Capture,
    track: TrackId,
    writer: EventsWriter,
    /// The put that shows it.
    put: FactRef,
}

impl Track {
    /// Begins the track of the bus `source` in `session`, its first transfer at `zero`, and shows it.
    ///
    /// # Errors
    ///
    /// When the store refuses the run: nothing of it is left on the session.
    pub(crate) fn begin<S: RecordedSession>(session: &S, source: &SourceRefOwned, zero: Tick) -> Result<Self, Failure> {
        let (nonce, captures) = {
            let mut tapes = session.tapes();
            (tapes.take_nonce(), tapes.captures().clone())
        };
        let clock = captures.file_clock(nonce);
        captures.place_file(clock, zero)?;
        match Run::begin(&captures, (nonce, clock), source) {
            Ok(run) => Ok(Self { captures, clock, zero, run, end: Tick(0) }),
            Err(error) => {
                // the refusal is told; a clock that stays placed holds no run
                captures.unplace_file(clock).ok();
                Err(error.into())
            }
        }
    }

    /// Writes `transfer`, which stands at `at`. Where transfers were `lost` before it, the track has a gap up to it.
    ///
    /// # Errors
    ///
    /// When the store takes no more.
    pub(crate) fn push(&mut self, transfer: &SpiTransferOwned, at: Placed, lost: bool) -> Result<(), Failure> {
        let payload = transfer.to_ww_bytes_owned().map_err(Failure::Encode)?;
        let (start, end) = (self.own(at.start), self.own(at.end));
        if lost {
            self.gap(start)?;
        }
        self.run.writer.push(start, end, 0, &payload).map_err(CaptureError::from)?;
        self.end = self.end.max(end);
        Ok(())
    }

    /// The track, as the session's commands name it.
    pub(crate) fn named(&self) -> TrackRef {
        TrackRef { run: self.run.capture.id(), track: self.run.track }
    }

    /// `at` of the session on the track's clock.
    fn own(&self, at: Tick) -> Tick {
        Tick(at.0.saturating_sub(self.zero.0))
    }

    /// Says that what was on the bus up to `to` is not known.
    fn gap(&mut self, to: Tick) -> Result<(), Failure> {
        self.run.writer.gap(to).map_err(CaptureError::from)?;
        self.end = self.end.max(to);
        Ok(())
    }

    /// Ends the track and puts it on the gathering tape of `session`. Where transfers were lost after the last one, the
    /// track has a gap up to `lost_until`.
    ///
    /// # Errors
    ///
    /// [Failure::Closed] when the session holds another project by now, else what the store or the tapes refuse.
    pub(crate) fn finish<S: RecordedSession>(mut self, session: &S, lost_until: Option<Tick>) -> Result<(), Failure> {
        let is_here = Arc::ptr_eq(session.tapes().captures().store(), self.captures.store());
        if !is_here {
            // the store of a project that closed takes no more
            self.captures.withdraw(self.run.put, &[self.run.track]).ok();
            return Err(Failure::Closed);
        }
        // a store that takes no more keeps what it has: the track is ended all the same
        let gap = lost_until.map_or(Ok(()), |until| self.gap(self.own(until)));
        let Self { captures, clock, run, end, .. } = self;
        let Run { capture, track, writer, put } = run;
        drop(writer);
        let run = capture.id();
        let span = TickSpan::new(Tick(0), end).expect("a track ends no earlier than it begins");
        let ended = capture.close().map_err(Failure::Store).and_then(|()| {
            let recorded = Recorded { run, tracks: &[track], clock, span };
            let placed = session.change_tapes(|tapes| tapes.add_recorded(recorded, Joins::Gathering, None));
            placed.map(drop).map_err(Failure::Tape)
        });
        // on its tape it shows over its own span
        captures.withdraw(put, &[track])?;
        ended.and(gap)
    }
}

impl Run {
    /// Begins the run told by `nonce` on `clock`, with the track of the bus `source`, and shows it.
    fn begin(captures: &Captures, (nonce, clock): (u64, ClockKey), source: &SourceRefOwned) -> Result<Self, CaptureError> {
        let mut capture = captures.begin_file(nonce, clock, None)?;
        let id = capture.id();
        let shape = EventsTrack {
            label: SPI_LABEL,
            dimensions: &[(BUS_DIMENSION, source.path.as_str()), (DEVICE_DIMENSION, source.role.0.as_str())],
            item_crate: ITEMS_VERSION,
            item_path: SPI_TRANSFER_PATH,
            item_wire: WIRE,
            spans: true,
        };
        let added = capture.add_events(&shape, TrackHints::default());
        let shown = added.and_then(|(track, writer)| Ok((track, writer, captures.show_open(id, &[track], (clock, Tick(0)))?)));
        match shown {
            Ok((track, writer, put)) => Ok(Self { capture, track, writer, put }),
            Err(error) => {
                // the refusal is told; an empty run that stays shows nowhere
                capture.abort("the track was refused").and_then(|()| captures.drop_run(id)).ok();
                Err(error)
            }
        }
    }
}

//! `capture`: whether the session records, through [sw_session::Tapes].
//!
//! No source is live until the session records device ports (TL-1), so `record` finds nothing to record. The reads
//! of tracks answer `unimplemented` until the tracks they read are recorded.

use crate::Shared;
use crate::session::tape_name;
use std::sync::Arc;
use sw_api_types::{SessionTime, TapeId, TimeRange, TrackRef, eventfull_core};
use sw_capture_api::{
    CaptureError, CaptureState, ItemDetailOwned, ItemPageOwned, ItemQueryOwned, ItemViewOwned, LIVE_TRACKS_MAX, Measure, MeasurementOwned,
    RecordSpecOwned, StoppedTapeOwned, TrackFilterOwned, TrackPageOwned, TrackSummaryOwned, TrackTick,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// What a capture command answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// The `capture` area, as [Commands](crate::Commands) serves it.
pub struct CaptureArea<'a> {
    shared: &'a Arc<Shared>,
}

impl<'a> CaptureArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }
}

impl sw_capture_api::Capture for CaptureArea<'_> {
    async fn record(&self, _cx: &CallContext, spec: RecordSpecOwned) -> Reply<TapeId> {
        if self.shared.tapes().recording().is_some() {
            return Err(CallError::Api(CaptureError::Recording));
        }
        match spec.sources {
            // TODO(TL-1): record the device ports the session reaches.
            Some(_) => Err(Error::unimplemented("capture.record of named sources").into()),
            None => Err(CallError::Api(CaptureError::NoSources)),
        }
    }

    async fn stop(&self, _cx: &CallContext) -> Reply<StoppedTapeOwned> {
        let now = self.shared.clock.now();
        let stopped = self.shared.change_tapes(|tapes| {
            tapes.stop_recording(now).map(|tape| StoppedTapeOwned {
                tape: tape.id(),
                name: tape_name(tape),
                range: TimeRange { start: tape.start(), end: now },
            })
        });
        stopped.ok_or(CallError::Api(CaptureError::NotRecording))
    }

    async fn state(&self, _cx: &CallContext) -> Reply<CaptureState> {
        Ok(match self.shared.tapes().recording() {
            Some((tape, since)) => CaptureState::Recording { tape, since },
            None => CaptureState::Idle,
        })
    }

    async fn tracks(&self, _cx: &CallContext, _filter: TrackFilterOwned, _after: Option<TrackRef>, _limit: u16) -> Reply<TrackPageOwned> {
        // TODO(TL-1): list the tracks of the session's tapes.
        Err(Error::unimplemented("capture.tracks").into())
    }

    async fn summary(&self, _cx: &CallContext, _track: TrackRef, _range: Option<TimeRange>) -> Reply<TrackSummaryOwned> {
        // TODO(TL-1): summarize a track from the store's summaries.
        Err(Error::unimplemented("capture.summary").into())
    }

    async fn items(&self, _cx: &CallContext, _query: ItemQueryOwned) -> Reply<ItemPageOwned> {
        // TODO(TL-1): read a page of a track's items.
        Err(Error::unimplemented("capture.items").into())
    }

    async fn item(&self, _cx: &CallContext, _item: eventfull_core::ItemRef) -> Reply<ItemDetailOwned> {
        // TODO(TL-1): read one item in full.
        Err(Error::unimplemented("capture.item").into())
    }

    async fn value_at(&self, _cx: &CallContext, _track: TrackRef, _at: SessionTime) -> Reply<Option<ItemViewOwned>> {
        // TODO(TL-1): read the item in force at a time.
        Err(Error::unimplemented("capture.value_at").into())
    }

    async fn measure(&self, _cx: &CallContext, _track: TrackRef, _range: TimeRange, _measure: Measure) -> Reply<MeasurementOwned> {
        // TODO(TL-1): measure a track over a range.
        Err(Error::unimplemented("capture.measure").into())
    }

    async fn live(
        &self,
        _cx: &CallContext,
        _tracks: MaxLen<Vec<TrackRef>, LIVE_TRACKS_MAX>,
        _every: Millis<u32>,
    ) -> Result<Result<((), ItemStream<TrackTick>), CaptureError>, Error> {
        // TODO(TL-1): stream the latest values of tracks being recorded.
        Err(Error::unimplemented("capture.live"))
    }
}

//! `capture`: records the session's sources onto its tapes, through [sw_session::Tapes].

use crate::read;
use crate::session::tape_name;
use crate::shared::Shared;
use std::sync::Arc;
use sw_api_types::{SessionTime, TapeId, TimeRange, TrackRef};
use sw_capture_api::{
    CaptureError, CaptureState, ItemDetailOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, LIVE_TRACKS_MAX, Measure,
    MeasurementOwned, RecordSpecOwned, StoppedTapeOwned, TrackFilterOwned, TrackPageOwned, TrackSummaryOwned, TrackTick,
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
    async fn record(&self, cx: &CallContext, spec: RecordSpecOwned) -> Reply<TapeId> {
        crate::record::record(self.shared, cx, spec).await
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

    async fn tracks(&self, _cx: &CallContext, filter: TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
        read::tracks(self.shared, &filter, after, limit)
    }

    async fn summary(&self, _cx: &CallContext, track: TrackRef, range: Option<TimeRange>) -> Reply<TrackSummaryOwned> {
        read::summary(self.shared, track, range)
    }

    async fn items(&self, _cx: &CallContext, query: ItemQueryOwned) -> Reply<ItemPageOwned> {
        read::page(self.shared, &query)
    }

    async fn item(&self, _cx: &CallContext, item: ItemPlace) -> Reply<ItemDetailOwned> {
        read::item(self.shared, item)
    }

    async fn value_at(&self, _cx: &CallContext, track: TrackRef, at: SessionTime) -> Reply<Option<ItemViewOwned>> {
        read::value_at(self.shared, track, at)
    }

    async fn measure(&self, _cx: &CallContext, track: TrackRef, range: TimeRange, measure: Measure) -> Reply<MeasurementOwned> {
        read::measure(self.shared, track, range, measure)
    }

    async fn live(
        &self,
        _cx: &CallContext,
        tracks: MaxLen<Vec<TrackRef>, LIVE_TRACKS_MAX>,
        every: Millis<u32>,
    ) -> Result<Result<((), ItemStream<TrackTick>), CaptureError>, Error> {
        match read::live(self.shared, &tracks, every) {
            Ok(ticks) => Ok(Ok(((), ticks))),
            Err(error) => error.into_api().map(Err),
        }
    }
}

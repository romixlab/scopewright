//! `capture`: records the session's sources onto its tapes, through [sw_session::Tapes].

use crate::process::Process;
use crate::read;
use std::sync::Arc;
use sw_api_types::{SessionTime, SourceRefOwned, TapeRun, TimeRange, TrackRef};
use sw_capture_api::{
    CaptureError, CaptureState, ItemDetailOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, LIVE_TRACKS_MAX, Measure,
    MeasurementOwned, RECORD_SOURCES_MAX, RecordSpecOwned, StoppedTapeOwned, TrackFilterOwned, TrackPageOwned, TrackSummaryOwned,
    TrackTick,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// What a capture command answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// The `capture` area, as [Commands](crate::Commands) serves it.
pub struct CaptureArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> CaptureArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_capture_api::Capture for CaptureArea<'_> {
    async fn record(&self, cx: &CallContext, spec: RecordSpecOwned) -> Reply<TapeRun> {
        crate::record::record(self.process, cx, spec).await
    }

    async fn stop(&self, cx: &CallContext, sources: Option<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>>) -> Reply<StoppedTapeOwned> {
        crate::record::stop(self.process, cx, sources.as_ref().map(|sources| sources.as_slice()))
    }

    async fn state(&self, cx: &CallContext) -> Reply<CaptureState> {
        let session = self.process.session(cx);
        Ok(match session.tapes().recording() {
            Some((at, since)) => CaptureState::Recording { at, since },
            None => CaptureState::Idle,
        })
    }

    async fn recorded(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>> {
        let session = self.process.session(cx);
        let recorded = MaxLen::new(crate::record::recorded(&session));
        Ok(recorded.expect("a session records at most RECORD_SOURCES_MAX sources: a record of more is refused"))
    }

    async fn tracks(&self, cx: &CallContext, filter: TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
        let session = self.process.session(cx);
        read::tracks(&session, &filter, after, limit)
    }

    async fn summary(&self, cx: &CallContext, track: TrackRef, range: Option<TimeRange>) -> Reply<TrackSummaryOwned> {
        let session = self.process.session(cx);
        read::summary(&session, track, range)
    }

    async fn items(&self, cx: &CallContext, query: ItemQueryOwned) -> Reply<ItemPageOwned> {
        let session = self.process.session(cx);
        read::page(&session, &query)
    }

    async fn item(&self, cx: &CallContext, item: ItemPlace) -> Reply<ItemDetailOwned> {
        let session = self.process.session(cx);
        read::item(&session, item)
    }

    async fn value_at(&self, cx: &CallContext, track: TrackRef, at: SessionTime) -> Reply<Option<ItemViewOwned>> {
        let session = self.process.session(cx);
        read::value_at(&session, track, at)
    }

    async fn measure(&self, cx: &CallContext, track: TrackRef, range: TimeRange, measure: Measure) -> Reply<MeasurementOwned> {
        let session = self.process.session(cx);
        read::measure(&session, track, range, measure)
    }

    async fn live(
        &self,
        cx: &CallContext,
        tracks: MaxLen<Vec<TrackRef>, LIVE_TRACKS_MAX>,
        every: Millis<u32>,
    ) -> Result<Result<((), ItemStream<TrackTick>), CaptureError>, Error> {
        let session = self.process.session(cx);
        match read::live(&session, &tracks, every) {
            Ok(ticks) => Ok(Ok(((), ticks))),
            Err(error) => error.into_api().map(Err),
        }
    }
}

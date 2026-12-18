//! `capture`: records the session's sources onto its tapes, through [sw_session::Tapes].

use crate::lock::locked;
use crate::process::Process;
use crate::read;
use crate::session::tape_name;
use std::sync::Arc;
use sw_api_types::{SessionTime, TapeRun, TimeRange, TrackId, TrackRef};
use sw_capture_api::{
    ANALYSES_MAX, AnalysisOfferOwned, CaptureError, CaptureState, ItemDetailOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned,
    LIVE_TRACKS_MAX, Measure, MeasurementOwned, RecordSpecOwned, StoppedTapeOwned, TrackFilterOwned, TrackPageOwned, TrackSummaryOwned,
    TrackTick,
};
use sw_jobs::Offer;
use sw_session_api::JobStateOwned;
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

    async fn stop(&self, cx: &CallContext) -> Reply<StoppedTapeOwned> {
        let session = self.process.session(cx);
        let now = session.clock.now();
        let stopped = session.change_tapes(|tapes| {
            tapes.stop_recording(now).map(|(tape, run)| StoppedTapeOwned {
                tape: tape.id(),
                run: run.id(),
                name: tape_name(tape),
                range: TimeRange { start: run.start(), end: now },
            })
        });
        stopped.ok_or(CallError::Api(CaptureError::NotRecording))
    }

    async fn state(&self, cx: &CallContext) -> Reply<CaptureState> {
        let session = self.process.session(cx);
        Ok(match session.tapes().recording() {
            Some((at, since)) => CaptureState::Recording { at, since },
            None => CaptureState::Idle,
        })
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

    async fn analyses(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<AnalysisOfferOwned>, ANALYSES_MAX>> {
        let session = self.process.session(cx);
        let store = session.tapes().captures().store().clone();
        let known = sw_jobs::Known {
            spectrograms: spectrograms(&session),
            bursts: sw_jobs::bursts::list(&*session),
            presets: locked(&self.process.bursts_presets).clone(),
            rates: sw_jobs::rate::list(&*session),
            running: session
                .work
                .jobs()
                .list()
                .filter(|job| job.state == JobStateOwned::Running)
                .map(|job| job.id)
                .collect(),
        };
        let offers = sw_jobs::offers::of(&store, track, &known);
        Ok(MaxLen::new(offers.into_iter().map(offer_wire).collect()).expect("ANALYSES_MAX bounds a track's lane"))
    }
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(not(target_arch = "wasm32"))]
fn spectrograms(session: &crate::state::Session) -> Vec<sw_session_api::SpectrogramInfo> {
    sw_jobs::spectrogram::list(session)
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(target_arch = "wasm32")]
fn spectrograms(_session: &crate::state::Session) -> Vec<sw_session_api::SpectrogramInfo> {
    Vec::new()
}

/// `offer` as the wire says it.
fn offer_wire(offer: Offer) -> AnalysisOfferOwned {
    AnalysisOfferOwned {
        id: clipped(offer.id),
        label: clipped(offer.label),
        hover: clipped(offer.hover),
        off: offer.off.map(clipped),
        menu: MaxLen::new(offer.menu.into_iter().map(clipped).collect()).expect("a lane's entry sits in at most OFFER_MENU_MAX submenus"),
        checked: offer.checked,
    }
}

/// `text`, cut to the bound its field holds.
fn clipped<const N: usize>(text: String) -> MaxLen<String, N> {
    MaxLen::new(sw_actors::clipped(&text, N)).expect("clipped to the bound")
}

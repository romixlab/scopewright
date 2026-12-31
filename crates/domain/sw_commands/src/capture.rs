//! `capture`: records the session's sources onto its tapes, through [sw_session::Tapes].

use crate::asked;
use crate::process::Process;
use crate::working::within;
use std::sync::Arc;
use sw_api_types::{SessionTime, SourceRefOwned, TapeRun, TimeRange, TrackRef};
use sw_capture_api::{
    Appended, AskErrorOwned, BLOCK_FRAMES_MAX, BLOCK_LEVELS_MAX, BusFrameOwned, CaptureError, CaptureState, EVENT_FIELDS_MAX,
    FieldInfoOwned, FoundOwned, ItemDetailOwned, ItemPageOwned, ItemPlace, ItemQueryOwned, ItemViewOwned, JsonTextOwned, LIVE_TRACKS_MAX,
    MADE_NUMBERS_MAX, MADE_TRACKS_MAX, MADE_VALUES_MAX, MadeItemOwned, Measure, MeasurementOwned, NewBlockTracksOwned, NewTracksOwned,
    RECORD_SOURCES_MAX, RecordErrorOwned, RecordSpecOwned, RecordStartedOwned, SampleBlockOwned, SamplesSpec, SoughtOwned, SpanSpecOwned,
    StoppedTapeOwned, TrackFilterOwned, TrackPageOwned, TrackSummaryOwned, TrackTick, ValuesPageOwned, ValuesQueryOwned, WaitSpecOwned,
    WaitedOwned,
};
use sw_session_api::SessionError;
use sw_session_host::calls::connection;
use sw_track_reads as read;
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
    async fn record(&self, cx: &CallContext, spec: RecordSpecOwned) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
        crate::record_host::record(self.process, cx, spec).await
    }

    async fn stop(&self, cx: &CallContext, sources: Option<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>>) -> Reply<StoppedTapeOwned> {
        let session = self.process.session(cx)?;
        let stopped = sw_recording::record::stop(&**self.process, cx, sources.as_ref().map(|sources| sources.as_slice()))?;
        sw_script_track::recording(self.process, &session, connection(cx), false);
        Ok(stopped)
    }

    async fn state(&self, cx: &CallContext) -> Reply<CaptureState> {
        let session = self.process.session(cx)?;
        Ok(match session.tapes().recording() {
            Some((at, since)) => CaptureState::Recording { at, since },
            None => CaptureState::Idle,
        })
    }

    async fn recorded(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>> {
        let session = self.process.session(cx)?;
        let recorded = MaxLen::new(sw_recording::record::recorded(&*session));
        Ok(recorded.expect("a session records at most RECORD_SOURCES_MAX sources: a record of more is refused"))
    }

    async fn tracks(&self, cx: &CallContext, filter: TrackFilterOwned, after: Option<TrackRef>, limit: u16) -> Reply<TrackPageOwned> {
        let session = self.process.session(cx)?;
        read::tracks(&*session, &filter, after, limit)
    }

    async fn find(&self, cx: &CallContext, sought: SoughtOwned) -> Reply<FoundOwned> {
        let session = self.process.session(cx)?;
        sw_links::found(&**self.process, &session, &sought)
    }

    async fn summary(&self, cx: &CallContext, track: TrackRef, range: Option<TimeRange>) -> Reply<TrackSummaryOwned> {
        let session = self.process.session(cx)?;
        read::summary(&*session, track, range)
    }

    async fn items(&self, cx: &CallContext, query: ItemQueryOwned) -> Reply<ItemPageOwned> {
        let session = self.process.session(cx)?;
        read::page(&*session, &query)
    }

    async fn item(&self, cx: &CallContext, item: ItemPlace) -> Reply<ItemDetailOwned> {
        let session = self.process.session(cx)?;
        let mut detail = read::item(&*session, item)?;
        if crate::camera::hides(self.process, cx, (&session, &[item.track]))? {
            detail.payload = MaxLen::default();
        }
        Ok(detail)
    }

    async fn value_at(&self, cx: &CallContext, track: TrackRef, at: SessionTime) -> Reply<Option<ItemViewOwned>> {
        let session = self.process.session(cx)?;
        read::value_at(&*session, track, at)
    }

    async fn values_at(&self, cx: &CallContext, query: ValuesQueryOwned) -> Reply<ValuesPageOwned> {
        let session = self.process.session(cx)?;
        read::values_at(&*session, &query)
    }

    async fn measure(&self, cx: &CallContext, track: TrackRef, range: TimeRange, measure: Measure) -> Reply<MeasurementOwned> {
        let session = self.process.session(cx)?;
        read::measure(&*session, track, range, measure)
    }

    async fn live(
        &self,
        cx: &CallContext,
        tracks: MaxLen<Vec<TrackRef>, LIVE_TRACKS_MAX>,
        every: Millis<u32>,
    ) -> Result<Result<((), ItemStream<TrackTick>), CaptureError>, Error> {
        let of = self.process.fixed(cx)?;
        match read::live(&of.1, &tracks, every) {
            Ok(ticks) => Ok(Ok(((), self.process.items_of(connection(cx), &of, ticks)))),
            Err(error) => error.into_api().map(Err),
        }
    }

    async fn create_tracks(&self, cx: &CallContext, tracks: NewTracksOwned) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
        crate::made::create(self.process, cx, &tracks)
    }

    async fn append(&self, cx: &CallContext, track: TrackRef, items: MaxLen<Vec<MadeItemOwned>, MADE_VALUES_MAX>) -> Reply<Appended> {
        crate::made::append(self.process, cx, track, &items)
    }

    async fn fields(&self, cx: &CallContext, track: TrackRef) -> Reply<MaxLen<Vec<FieldInfoOwned>, EVENT_FIELDS_MAX>> {
        let fields = sw_jobs::fields::of(&*self.process.session(cx)?, track).map_err(|error| match error {
            CallError::Api(SessionError::Lookup { lookup }) => CallError::Api(CaptureError::Lookup { lookup }),
            CallError::Api(_) => CallError::Api(CaptureError::NotEvents),
            CallError::Common(error) => CallError::Common(error),
            error => Error::internal(error.to_string()).into(),
        })?;
        // a name too long to give back is one no filter takes
        let taken = fields.into_iter().filter_map(|field| {
            let (name, unit) = (MaxLen::new(field.name).ok()?, MaxLen::new(field.unit).unwrap_or_default());
            Some(FieldInfoOwned { name, unit, is_flag: field.is_flag })
        });
        Ok(MaxLen::new(taken.take(EVENT_FIELDS_MAX).collect()).expect("cut to EVENT_FIELDS_MAX"))
    }

    async fn append_samples(
        &self,
        cx: &CallContext,
        track: TrackRef,
        values: MaxLen<Vec<f64>, MADE_NUMBERS_MAX>,
        at: Option<SessionTime>,
    ) -> Reply<Appended> {
        crate::made::append_samples(self.process, cx, track, (&values, at))
    }

    async fn create_block_tracks(&self, cx: &CallContext, tracks: NewBlockTracksOwned) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
        crate::blocks::create(self.process, cx, &tracks)
    }

    async fn append_levels(
        &self,
        cx: &CallContext,
        track: TrackRef,
        levels: MaxLen<Vec<u8>, BLOCK_LEVELS_MAX>,
        at: Option<SessionTime>,
    ) -> Reply<Appended> {
        crate::blocks::append_levels(self.process, cx, track, (&levels, at))
    }

    async fn append_frames(
        &self,
        cx: &CallContext,
        track: TrackRef,
        frames: MaxLen<Vec<BusFrameOwned>, BLOCK_FRAMES_MAX>,
    ) -> Reply<Appended> {
        crate::blocks::append_frames(self.process, cx, track, &frames)
    }

    async fn finish(&self, cx: &CallContext, run: TapeRun) -> Reply<()> {
        crate::made::finish(self.process, cx, run)
    }

    async fn save_span(&self, cx: &CallContext, span: SpanSpecOwned) -> Reply<TapeRun> {
        crate::span::save(self.process, cx, &span).await
    }

    async fn wait_item(&self, cx: &CallContext, wait: WaitSpecOwned) -> Reply<WaitedOwned> {
        let of = self.process.fixed(cx)?;
        let waited = within(&of, sw_track_reads::wait_item(Arc::clone(&of.1), &wait)).await?;
        let read = |tracks: &[TrackRef], at| sw_script_track::read_by(self.process, &of.1, connection(cx), (tracks, at));
        match &waited {
            WaitedOwned::Item(item) => read(&[item.item.track], item.at),
            WaitedOwned::TimedOut { until } => read(&wait.tracks, *until),
            _ => {}
        }
        Ok(waited)
    }

    async fn questions(&self, _cx: &CallContext) -> Result<JsonTextOwned, CallError<AskErrorOwned>> {
        asked::listed()
    }

    async fn ask(&self, cx: &CallContext, question: JsonTextOwned) -> Result<JsonTextOwned, CallError<AskErrorOwned>> {
        let of = self.process.fixed(cx)?;
        within(&of, asked::ask(self.process, &of.1, &question)).await
    }

    async fn samples(
        &self,
        cx: &CallContext,
        spec: SamplesSpec,
    ) -> Result<Result<((), ItemStream<SampleBlockOwned>), CaptureError>, Error> {
        let session = self.process.session(cx)?;
        match read::samples(&*session, spec).await {
            Ok(blocks) => Ok(Ok(((), blocks))),
            Err(error) => error.into_api().map(Err),
        }
    }
}

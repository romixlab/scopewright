//! `session.analyses`: the analyses of the caller's session's tracks, run as jobs: spectrograms (TL-10), bursts
//! (TL-15), rates (TL-17), filter tracks (TL-263), heat maps (TL-264),
//! operators on a series (TL-283), the project's analysis scripts (SCR-4) and the programs of this PC (DEC-7), one set of
//! commands for every kind.

use super::{Reply, SessionArea};
use crate::lane_checks::{self, Anew};
use crate::process::Process;
use crate::program_starts::{self, START, START_SPAN};
use crate::state::Session;
use std::sync::Arc;
use sw_analyses_api::{
    ANALYSES_MAX, AnalysisInfoOwned, AnalysisKind, AnalysisOfferOwned, AnalysisPresetOwned, AnalysisSettingsOwned, OFFERS_MAX, PRESETS_MAX,
    ResultLane, SPLIT_CHANNELS_MAX, SpectrogramInfo,
};
use sw_api_types::{SessionId, TimeRange, TrackId, TrackRef};
use sw_jobs::Offer;
#[cfg(target_arch = "wasm32")]
use sw_session_api::SessionError;
use sw_session_api::{JobId, JobStateOwned};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
#[cfg(target_arch = "wasm32")]
use wire_weaver::call::CallError;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;

/// The name of `analyses.keep`'s write of the derived track, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const KEEP_TASK: &str = "sw-analysis-keep";

/// The name of the work that asks a script for its settings before its job begins, which runs the script, and that checks
/// those of a program.
const SETTINGS_TASK: &str = "sw-analysis-settings";

/// Why an analysis of a kind this build does not know is refused.
const NO_KIND: &str = "a kind of analysis this build does not run";

/// Why the browser computes no spectrogram.
#[cfg(target_arch = "wasm32")]
const NO_SPECTROGRAMS: &str = "the web build reads no sound tracks yet";

/// The `analyses` level of `session`, as [Commands](crate::Commands) serves it.
pub struct AnalysesLevel<'a> {
    /// The area it is a level of, whose helpers it shares.
    area: SessionArea<'a>,
}

impl<'a> AnalysesLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { area: SessionArea::new(process) }
    }
}

impl sw_analyses_api::Analyses for AnalysesLevel<'_> {
    async fn start(&self, cx: &CallContext, track: TrackRef, lane: Option<ResultLane>, settings: AnalysisSettingsOwned) -> Reply<JobId> {
        self.begin((cx, START), (track, lane, None), settings).await
    }

    async fn start_span(&self, cx: &CallContext, track: TrackRef, span: TimeRange, settings: AnalysisSettingsOwned) -> Reply<JobId> {
        self.begin((cx, START_SPAN), (track, None, Some(span)), settings).await
    }

    async fn split(&self, cx: &CallContext, track: TrackRef) -> Reply<MaxLen<Vec<TrackRef>, SPLIT_CHANNELS_MAX>> {
        let session = self.area.analysed(cx, track)?;
        sw_jobs::operator::split((&session, self.area.me(cx)?), track)
    }

    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<AnalysisInfoOwned>, ANALYSES_MAX>> {
        let session = self.area.session(cx)?;
        let list = spectrograms(&session)
            .into_iter()
            .map(AnalysisInfoOwned::Spectrogram)
            .chain(sw_jobs::bursts::list(&*session).into_iter().map(AnalysisInfoOwned::Bursts))
            .chain(sw_jobs::rate::list(&*session).into_iter().map(AnalysisInfoOwned::Rate))
            .chain(sw_jobs::filter::list(&*session).into_iter().map(AnalysisInfoOwned::Filter))
            .chain(sw_jobs::heat_map::list(&*session).into_iter().map(AnalysisInfoOwned::HeatMap))
            .chain(sw_jobs::packets::list(&*session).into_iter().map(AnalysisInfoOwned::Packets))
            .chain(sw_jobs::operator::list(&*session).into_iter().map(AnalysisInfoOwned::Operator))
            .chain(sw_jobs::scripted::list(&*session).into_iter().map(AnalysisInfoOwned::Script))
            .chain(sw_jobs::programmed::list(&*session).into_iter().map(AnalysisInfoOwned::Program));
        Ok(MaxLen::new(list.collect()).expect("the session keeps at most ANALYSES_MAX"))
    }

    async fn drop(&self, cx: &CallContext, track: TrackRef, kind: AnalysisKind, lane: ResultLane) -> Reply<()> {
        let (process, session) = (self.area.process, self.area.session(cx)?);
        let gone = sw_jobs::lineage::outputs(&known(process, &session), (track.track, kind, lane));
        let lost = lane_checks::about_to_lose(process, &session, &gone);
        drop_lane(&session, (track, kind, lane))?;
        lane_checks::note_removed((cx, &session), &lost);
        Ok(())
    }

    async fn keep(&self, cx: &CallContext, track: TrackRef) -> Reply<()> {
        let session = self.area.session(cx)?;
        let tasks = Arc::clone(&session.tasks);
        sw_session_host::host::blocking(&*tasks, KEEP_TASK, move || sw_jobs::recipes::keep_derived(&*session, track)).await?
    }

    async fn offers(&self, cx: &CallContext, track: TrackId) -> Reply<MaxLen<Vec<AnalysisOfferOwned>, OFFERS_MAX>> {
        let session = self.area.session(cx)?;
        let captures = session.tapes().captures().clone();
        let known = known(self.area.process, &session);
        let selection = session.view().get().selection.range;
        let offers = sw_jobs::offers::of(&captures, track, (&known, selection));
        // the scripts and the other series of a project make any number; the lane's own entries come first
        let offers = offers.into_iter().take(OFFERS_MAX).map(offer_wire).collect();
        Ok(MaxLen::new(offers).expect("cut to OFFERS_MAX"))
    }

    async fn presets(&self, cx: &CallContext) -> Reply<MaxLen<Vec<AnalysisPresetOwned>, PRESETS_MAX>> {
        let presets = presets_of(self.area.process, self.area.session(cx)?.id);
        Ok(MaxLen::new(presets).expect("the process keeps at most PRESETS_MAX"))
    }

    async fn recompute(&self, cx: &CallContext, track: TrackId) -> Reply<JobId> {
        let session = self.area.session(cx)?;
        let me = self.area.me(cx)?;
        let store = session.tapes().captures().store().clone();
        let known = known(self.area.process, &session);
        crate::camera::let_read(self.area.process, cx, (&session, &sw_jobs::handed(&known, track)))?;
        let plan = sw_jobs::recompute::plan(&store, &known, track).map_err(|off| sw_session_host::calls::wrong_state(&off.short()))?;
        let job = sw_jobs::recompute::run((&session, me), &plan)?;
        lane_checks::follow(self.area.process, (cx, &session), Anew::Whole(track));
        Ok(job)
    }

    async fn set_span(&self, cx: &CallContext, track: TrackId, span: Option<TimeRange>) -> Reply<JobId> {
        use sw_jobs::respan::{Refused, refused, set};
        let session = self.area.session(cx)?;
        let me = self.area.me(cx)?;
        let captures = session.tapes().captures().clone();
        let known = known(self.area.process, &session);
        let no = |why: Refused| sw_session_host::calls::wrong_state(why.short());
        if let Some(why) = refused(&captures, &known, (track, span)) {
            return Err(no(why));
        }
        crate::camera::let_read(self.area.process, cx, (&session, &sw_jobs::handed(&known, track)))?;
        let tasks = Arc::clone(&session.tasks);
        let held = Arc::clone(&session);
        let set = sw_session_host::host::blocking(&*tasks, SETTINGS_TASK, move || set((&held, me), (track, span))).await?;
        // it may have gone since it was looked at
        let job = set.unwrap_or_else(|| Err(no(Refused::Unknown)))?;
        lane_checks::follow(self.area.process, (cx, &session), Anew::ByJob(job));
        Ok(job)
    }
}

/// Drops the result lane `lane` of an analysis of `kind` over `track`, with every part of it.
pub(crate) fn drop_lane(session: &Session, (track, kind, lane): (TrackRef, AnalysisKind, ResultLane)) -> Reply<()> {
    match kind {
        AnalysisKind::Spectrogram => drop_spectrogram(session, (track, lane)),
        AnalysisKind::Bursts => sw_jobs::bursts::drop_one(session, (track, lane)),
        AnalysisKind::Rate => sw_jobs::rate::drop_one(session, (track, lane)),
        AnalysisKind::Filter => sw_jobs::filter::drop_one(session, (track, lane)),
        AnalysisKind::HeatMap => sw_jobs::heat_map::drop_one(session, (track, lane)),
        AnalysisKind::Packets => sw_jobs::packets::drop_one(session, (track, lane)),
        AnalysisKind::Operator => sw_jobs::operator::drop_one(session, (track, lane)),
        AnalysisKind::Script => sw_jobs::scripted::drop_lane(session, (track, lane)),
        AnalysisKind::Program => sw_jobs::programmed::drop_lane(session, (track, lane)),
        AnalysisKind::Unknown(_) => Err(Error::unimplemented(NO_KIND).into()),
    }
}

/// The presets of the bursts lanes in `session`: those its project sets, else the app's.
fn presets_of(process: &Process, session: SessionId) -> Vec<AnalysisPresetOwned> {
    let own = locked(&process.settings).own(session, "bursts");
    own.map_or_else(
        || locked(&process.analysis_presets).clone(),
        |settings| sw_jobs::bursts::presets(&settings.bursts).0,
    )
}

/// What the analyses of `session`, one of `process`, are now, with its presets and the jobs that run.
pub(crate) fn known(process: &Process, session: &Session) -> sw_jobs::Known {
    let jobs = session.work.jobs();
    let running = jobs.list().filter(|job| job.state == JobStateOwned::Running).map(|job| job.id).collect();
    drop(jobs);
    let recording = session.tapes().recording().map(|(at, _)| at.run);
    sw_jobs::Known {
        spectrograms: spectrograms(session),
        bursts: sw_jobs::bursts::list(session),
        presets: presets_of(process, session.id),
        rates: sw_jobs::rate::list(session),
        filters: sw_jobs::filter::list(session),
        heat_maps: sw_jobs::heat_map::list(session),
        packets: sw_jobs::packets::list(session),
        operators: sw_jobs::operator::list(session),
        scripted: sw_jobs::scripted::list(session),
        analysis_scripts: process.scripts.of_use(session.id, sw_script_api::ScriptUse::Analysis),
        programmed: sw_jobs::programmed::list(session),
        programs: sw_jobs::Host::programs(session),
        running,
        recording,
    }
}

impl AnalysesLevel<'_> {
    /// Starts, for the command at `path`, the analysis `settings` names over lane `lane` of `track`; a new lane covers `span`
    /// alone (TL-255). The checks that read the lane follow it (SCR-13).
    async fn begin(
        &self,
        (cx, path): (&CallContext, &str),
        on: (TrackRef, Option<ResultLane>, Option<TimeRange>),
        settings: AnalysisSettingsOwned,
    ) -> Reply<JobId> {
        // taken before anything else can end the call, so that no later one finds the leave of this one
        let may_send = program_starts::let_start(self.area.process, cx, path, &settings)?;
        let session = self.area.analysed(cx, on.0)?;
        if matches!(settings, AnalysisSettingsOwned::Script(_) | AnalysisSettingsOwned::Program(_)) {
            // it gets the items as they are; the other kinds make numbers of when they came
            crate::camera::let_read(self.area.process, cx, (&session, &[on.0]))?;
        }
        let job = start_of_kind((&session, self.area.me(cx)?), on, (settings, may_send)).await?;
        lane_checks::follow(self.area.process, (cx, &session), Anew::ByJob(job));
        Ok(job)
    }
}

/// Starts the analysis of the kind `settings` are of; a program with the network only where the call `may_send` data out.
async fn start_of_kind(
    me: (&Arc<Session>, sw_api_types::ActorId),
    on: (TrackRef, Option<ResultLane>, Option<TimeRange>),
    (settings, may_send): (AnalysisSettingsOwned, bool),
) -> Reply<JobId> {
    match settings {
        AnalysisSettingsOwned::Spectrogram(settings) => spectrogram(me, on, settings),
        AnalysisSettingsOwned::Bursts(settings) => sw_jobs::bursts::start(me, on, settings),
        AnalysisSettingsOwned::Rate(settings) => sw_jobs::rate::start(me, on, settings),
        AnalysisSettingsOwned::Filter(settings) => sw_jobs::filter::start(me, on, settings),
        AnalysisSettingsOwned::HeatMap(settings) => sw_jobs::heat_map::start(me, on, settings),
        AnalysisSettingsOwned::Packets(settings) => sw_jobs::packets::start(me, on, settings),
        AnalysisSettingsOwned::Operator(settings) => sw_jobs::operator::start(me, on, settings),
        AnalysisSettingsOwned::Script(settings) => script(me, on, settings).await,
        AnalysisSettingsOwned::Program(settings) => program(me, on, (settings, may_send)).await,
        AnalysisSettingsOwned::Unknown(_) => Err(Error::unimplemented(NO_KIND).into()),
    }
}

/// Starts the script `settings` names, its own settings asked on a thread that may block.
async fn script(
    (session, actor): (&Arc<Session>, sw_api_types::ActorId),
    on: (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: sw_analyses_api::ScriptedSettingsOwned,
) -> Reply<JobId> {
    let held = Arc::clone(session);
    let start = move || sw_jobs::scripted::start((&held, actor), on, settings);
    sw_session_host::host::blocking(&*session.tasks, SETTINGS_TASK, start).await?
}

/// Starts the program `settings` names, one with the network only where the call `may_send` data out. The track and the
/// settings are checked on a thread that may block.
async fn program(
    (session, actor): (&Arc<Session>, sw_api_types::ActorId),
    on: (TrackRef, Option<ResultLane>, Option<TimeRange>),
    (settings, may_send): (sw_analyses_api::ProgrammedSettingsOwned, bool),
) -> Reply<JobId> {
    let held = Arc::clone(session);
    let start = move || sw_jobs::programmed::start((&held, actor), on, (settings, may_send));
    sw_session_host::host::blocking(&*session.tasks, SETTINGS_TASK, start).await?
}

/// Starts the spectrogram of `track` on result lane `lane`, a new one over `span` with none; the browser computes none.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram(
    me: (&Arc<Session>, sw_api_types::ActorId),
    on: (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: sw_analyses_api::SpectrogramSettings,
) -> Reply<JobId> {
    sw_jobs::spectrogram::start(me, on, settings)
}

/// Starts the spectrogram of `track`; the browser computes none.
#[cfg(target_arch = "wasm32")]
fn spectrogram(
    _: (&Arc<Session>, sw_api_types::ActorId),
    _: (TrackRef, Option<ResultLane>, Option<TimeRange>),
    _: sw_analyses_api::SpectrogramSettings,
) -> Reply<JobId> {
    Err(Error::unavailable(NO_SPECTROGRAMS).into())
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(not(target_arch = "wasm32"))]
fn spectrograms(session: &Session) -> Vec<SpectrogramInfo> {
    sw_jobs::spectrogram::list(session)
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(target_arch = "wasm32")]
fn spectrograms(_session: &Session) -> Vec<SpectrogramInfo> {
    Vec::new()
}

/// Drops result lane `lane` of the spectrograms of `track`; the browser holds none.
#[cfg(not(target_arch = "wasm32"))]
fn drop_spectrogram(session: &Session, on: (TrackRef, ResultLane)) -> Reply<()> {
    sw_jobs::spectrogram::drop_one(session, on)
}

/// Drops result lane `lane` of the spectrograms of `track`; the browser holds none.
#[cfg(target_arch = "wasm32")]
fn drop_spectrogram(_session: &Session, _on: (TrackRef, ResultLane)) -> Reply<()> {
    Err(CallError::Api(SessionError::NotFound))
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

//! `session.analyses`: the analyses of the caller's session's tracks, run as jobs: spectrograms (TL-10), bursts
//! (TL-15), rates (TL-17), filter tracks (TL-263), heat maps (TL-264),
//! operators on a series (TL-283), the project's analysis scripts (SCR-4) and the programs of this PC (DEC-7), one set of
//! commands for every kind.

use super::{Reply, SessionArea};
use crate::known_analyses::NO_KIND;
use crate::known_analyses::drop_lane;
use crate::known_analyses::known;
use crate::known_analyses::presets_of;
use crate::known_analyses::spectrograms;
use crate::lane_checks::{self, Anew};
use crate::process::Process;
use crate::program_starts::{self, START, START_SPAN};
use crate::state::Session;
use std::sync::Arc;
use sw_analyses_api::{
    ANALYSES_MAX, AnalysisInfoOwned, AnalysisKind, AnalysisOfferOwned, AnalysisPresetOwned, AnalysisSettingsOwned, OFFERS_MAX, Operator,
    PRESETS_MAX, ResultLane, SPLIT_CHANNELS_MAX,
};
use sw_api_types::{TimeRange, TrackId, TrackRef};
use sw_jobs::Offer;
use sw_session_api::JobId;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;

/// The name of `analyses.keep`'s write of the derived track, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const KEEP_TASK: &str = "sw-analysis-keep";

/// The name of the work that asks a script for its settings before its job begins, which runs the script, and that checks
/// those of a program.
const SETTINGS_TASK: &str = "sw-analysis-settings";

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

    async fn sum(&self, cx: &CallContext, track: TrackRef, second: TrackId) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Sum(second))
    }

    async fn difference(&self, cx: &CallContext, track: TrackRef, second: TrackId) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Difference(second))
    }

    async fn product(&self, cx: &CallContext, track: TrackRef, second: TrackId) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Product(second))
    }

    async fn ratio(&self, cx: &CallContext, track: TrackRef, second: TrackId) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Ratio(second))
    }

    async fn scale(&self, cx: &CallContext, track: TrackRef, factor: f64, offset: f64) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Scale { factor, offset })
    }

    async fn absolute(&self, cx: &CallContext, track: TrackRef) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Absolute)
    }

    async fn derivative(&self, cx: &CallContext, track: TrackRef) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Derivative)
    }

    async fn integral(&self, cx: &CallContext, track: TrackRef) -> Reply<TrackRef> {
        self.operated(cx, track, Operator::Integral)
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
            .chain(sw_jobs::burst_groups::list(&*session).into_iter().map(AnalysisInfoOwned::BurstGroups))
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

impl AnalysesLevel<'_> {
    /// Makes a track of series `track` with `operator` (TL-283).
    fn operated(&self, cx: &CallContext, track: TrackRef, operator: Operator) -> Reply<TrackRef> {
        let session = self.area.analysed(cx, track)?;
        sw_jobs::operator::make((&session, self.area.me(cx)?), track, operator)
    }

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
// spirit-level: allow(function-complexity) one call per kind, a split would scatter them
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
        AnalysisSettingsOwned::BurstGroups(settings) => sw_jobs::burst_groups::start(me, on, settings),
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

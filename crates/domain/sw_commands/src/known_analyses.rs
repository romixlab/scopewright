//! The analyses of a session, of every kind: what they are now, and a result lane of one dropped.

use crate::process::Process;
use crate::state::Session;
use sw_analyses_api::{AnalysisKind, AnalysisPresetOwned, ResultLane, SpectrogramInfo};
use sw_api_types::{SessionId, TrackRef};
use sw_session_api::JobStateOwned;
use sw_session_api::SessionError;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use wire_weaver::call::Error;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Why an analysis of a kind this build does not know is refused.
pub(crate) const NO_KIND: &str = "a kind of analysis this build does not run";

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
        burst_groups: sw_jobs::burst_groups::list(session),
        operators: sw_jobs::operator::list(session),
        scripted: sw_jobs::scripted::list(session),
        analysis_scripts: process.scripts.of_use(session.id, sw_script_api::ScriptUse::Analysis),
        programmed: sw_jobs::programmed::list(session),
        programs: sw_jobs::Host::programs(session),
        running,
        recording,
    }
}

/// Drops the result lane `lane` of an analysis of `kind` over `track`, with every part of it.
// spirit-level: allow(function-complexity) one call per kind, a split would scatter them
pub(crate) fn drop_lane(session: &Session, (track, kind, lane): (TrackRef, AnalysisKind, ResultLane)) -> Reply<()> {
    match kind {
        AnalysisKind::Spectrogram => drop_spectrogram(session, (track, lane)),
        AnalysisKind::Bursts => sw_jobs::bursts::drop_one(session, (track, lane)),
        AnalysisKind::Rate => sw_jobs::rate::drop_one(session, (track, lane)),
        AnalysisKind::Filter => sw_jobs::filter::drop_one(session, (track, lane)),
        AnalysisKind::HeatMap => sw_jobs::heat_map::drop_one(session, (track, lane)),
        AnalysisKind::Packets => sw_jobs::packets::drop_one(session, (track, lane)),
        AnalysisKind::BurstGroups => sw_jobs::burst_groups::drop_one(session, (track, lane)),
        AnalysisKind::Operator => sw_jobs::operator::drop_one(session, (track, lane)),
        AnalysisKind::Script => sw_jobs::scripted::drop_lane(session, (track, lane)),
        AnalysisKind::Program => sw_jobs::programmed::drop_lane(session, (track, lane)),
        AnalysisKind::Unknown(_) => Err(Error::unimplemented(NO_KIND).into()),
    }
}

/// The presets of the bursts lanes in `session`: those its project sets, else the app's.
pub(crate) fn presets_of(process: &Process, session: SessionId) -> Vec<AnalysisPresetOwned> {
    let own = locked(&process.settings).own(session, "bursts");
    own.map_or_else(
        || locked(&process.analysis_presets).clone(),
        |settings| sw_jobs::bursts::presets(&settings.bursts).0,
    )
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spectrograms(session: &Session) -> Vec<SpectrogramInfo> {
    sw_jobs::spectrogram::list(session)
}

/// The session's spectrograms, of its store now; none in the browser, which computes none.
#[cfg(target_arch = "wasm32")]
pub(crate) fn spectrograms(_session: &Session) -> Vec<SpectrogramInfo> {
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

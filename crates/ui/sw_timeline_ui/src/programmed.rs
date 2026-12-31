//! The decoders and analyses of programs on this PC from a lane's menu (DEC-7). Analyse and the name of one runs its program
//! over the lane, with the settings the program starts with; its tracks show as lanes below. The menu of each of them holds
//! Compute and Remove. What the menus offer is `sw_jobs::offers`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, compute_or_remove, started};
use sw_api::Caller;
use sw_api::sw_analyses_api::{AnalysisSettingsOwned, ProgrammedInfoOwned, ProgrammedSettingsOwned};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;
use sw_jobs::program::ProgramSource;
use ww_api::prelude::MaxLen;

/// The settings of the one of `programs` that entry `id` names, those it starts with; `None` for another entry's id.
pub(crate) fn chosen(programs: &[ProgramSource], id: &str) -> Option<AnalysisSettingsOwned> {
    let source = sw_jobs::programmed::chosen(programs, id)?;
    let settings = ProgrammedSettingsOwned {
        program: MaxLen::new(source.program.clone()).ok()?,
        pipeline: MaxLen::new(source.pipeline.clone()).ok()?,
        settings: MaxLen::new(String::new()).ok()?,
    };
    Some(settings.into())
}

/// The call that runs the one of `programs` that entry `id` names over `track` of `store`; `None` for another entry's id, or
/// where `track` is gone.
pub(crate) fn start(api: Caller, (store, programs): (&Store, &[ProgramSource]), (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    let settings = chosen(programs, id)?;
    let input = sw_jobs::programmed::input_of(store, track)?;
    let what = "Program".to_owned();
    Some((what.clone(), Box::pin(started(api, (input, None), settings, what))))
}

/// The command of entry `id` of the lane of `track`, a track of one of `results`, said in words, as a call to send; `None` for
/// another entry's id, or a track of no such result.
pub(crate) fn command(api: Caller, results: &[ProgrammedInfoOwned], (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    let ids = [sw_jobs::programmed::COMPUTE, sw_jobs::programmed::REMOVE];
    if !ids.contains(&id) {
        return None;
    }
    let of_track = |found: &&ProgrammedInfoOwned| found.output.track == track || found.more.iter().any(|more| more.track == track);
    let found = results.iter().find(of_track)?;
    let on = (found.input, found.lane, found.settings.clone().into());
    compute_or_remove(api, (Analysis::Program, ids), on, id)
}

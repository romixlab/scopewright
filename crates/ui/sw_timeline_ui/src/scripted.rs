//! The analysis scripts of a lane from its menu (SCR-4). Analyse ▸ a script's name runs that script over the lane, with
//! the settings the script itself names; its tracks show as lanes below. The menu of each of them holds Compute for the
//! runs placed on its input later (TL-244) and Remove. What the menus offer is `sw_jobs::offers`; this module only sends
//! the chosen command.

use crate::analysis_calls::{Analysis, Call, compute_or_remove, started};
use sw_api::Caller;
use sw_api::sw_analyses_api::{ScriptedInfoOwned, ScriptedSettingsOwned};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;
use ww_api::prelude::MaxLen;

/// The call that runs the script which entry `id` names over the series `track` of `store`; `None` for another entry's
/// id, or where `track` no longer holds a series.
pub(crate) fn start(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    let script = sw_jobs::scripted::chosen(id)?;
    let input = sw_jobs::series::series_of(store, track)?;
    let settings = ScriptedSettingsOwned { script, settings: MaxLen::new(String::new()).ok()? };
    let what = "Analysis script".to_owned();
    Some((what.clone(), Box::pin(started(api, (input, None), settings.into(), what))))
}

/// The command of entry `id` of the lane of `track`, a track of one of `results`, said in words, as a call to send; `None` for
/// another entry's id, or a track of no such result.
pub(crate) fn command(api: Caller, results: &[ScriptedInfoOwned], (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    let ids = [sw_jobs::scripted::COMPUTE, sw_jobs::scripted::REMOVE];
    if !ids.contains(&id) {
        return None;
    }
    let of_track = |found: &&ScriptedInfoOwned| found.output.track == track || found.more.iter().any(|more| more.track == track);
    let found = results.iter().find(of_track)?;
    let on = (found.input, found.lane, found.settings.clone().into());
    compute_or_remove(api, (Analysis::Script, ids), on, id)
}

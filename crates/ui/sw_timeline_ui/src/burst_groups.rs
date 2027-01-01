//! The groups of bursts from a bursts lane's menu (TL-388). Its menu offers Analyse ▸ Groups of bursts: each burst is
//! measured in the background, and a lane under it shows them again, coloured by the group of bursts they are like. That
//! lane's own menu holds what they are compared by, the number of groups and the fit, each ticked where it holds, Compute
//! for the runs placed later (TL-244) and Remove; a change measures them again.
//!
//! What the menu offers is `sw_jobs::burst_groups`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, begun, removed, started};
use sw_api::Caller;
use sw_api::sw_analyses_api::{BurstGroupsInfo, BurstGroupsSettings};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;

/// The call that begins the groups of the bursts of `track`; `None` where it no longer holds bursts.
pub(crate) fn start(api: Caller, store: &Store, track: TrackId) -> Option<(String, Call)> {
    let input = sw_jobs::burst_groups::bursts_of(store, track)?;
    Some(begun(api, input, BurstGroupsSettings::DEFAULT.into(), "Groups of bursts"))
}

/// The command of entry `id` of the lane of `groups`, said in words, as a call to send.
pub(crate) fn command(api: Caller, groups: &BurstGroupsInfo, id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::burst_groups::REMOVE {
        return Some(removed(api, Analysis::BurstGroups, (groups.input, groups.lane)));
    }
    let on = (groups.input, Some(groups.lane));
    if id == sw_jobs::burst_groups::COMPUTE {
        let what = "Compute waiting groups of bursts".to_owned();
        return Some((what.clone(), Box::pin(started(api, on, groups.settings.into(), what))));
    }
    let settings = sw_jobs::burst_groups::changed(groups.settings, id)?;
    let what = "New settings of groups of bursts".to_owned();
    Some((what.clone(), Box::pin(started(api, on, settings.into(), what))))
}

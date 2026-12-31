//! The rate of an events lane from its menu (TL-17). Any events lane's menu (bursts, decoded frames, edges, log lines)
//! offers Analyse ▸ Rate: the events are counted per window in the background and show as a series lane, a count per
//! window. That lane's own menu holds the window and the step, each ticked where it holds, Compute for the runs placed
//! on the events track later (TL-244) and Remove; a change counts them again and keeps the filter an agent set. What
//! the menu offers is `sw_jobs::rate`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, removed, started};
use sw_api::Caller;
use sw_api::sw_analyses_api::RateInfoOwned;

/// The command of entry `id` of the lane of `rate`, said in words, as a call to send.
pub(crate) fn command(api: Caller, rate: &RateInfoOwned, id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::rate::REMOVE {
        return Some(removed(api, Analysis::Rate, (rate.input, rate.lane)));
    }
    let on = (rate.input, Some(rate.lane));
    if id == sw_jobs::rate::COMPUTE {
        let what = "Compute waiting rates".to_owned();
        return Some((what.clone(), Box::pin(started(api, on, rate.settings.clone().into(), what))));
    }
    let settings = sw_jobs::rate::changed(&rate.settings, id)?;
    let what = "New rate settings".to_owned();
    Some((what.clone(), Box::pin(started(api, on, settings.into(), what))))
}

//! The bursts of a series lane from its menu (TL-15). Any series lane's menu offers Analyse ▸ Bursts: the bursts are
//! found in the background and show as an events lane right under the series, a span per burst. That lane's own menu
//! holds the thresholds, each ticked where it holds, the named presets of the app's settings, Compute for the runs
//! placed on the series later (TL-244) and Remove; a change finds them again.
//!
//! An entry that would give settings the session refuses stays in its menu, off, saying why. What the menu offers is
//! `sw_jobs::bursts`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, removed, started};
use sw_api::Caller;
use sw_api::sw_analyses_api::{AnalysisPresetOwned, BurstsInfo};

/// The command of entry `id` of the lane of `bursts`, said in words, as a call to send.
pub(crate) fn command(api: Caller, bursts: &BurstsInfo, presets: &[AnalysisPresetOwned], id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::bursts::REMOVE {
        return Some(removed(api, Analysis::Bursts, (bursts.input, bursts.lane)));
    }
    let on = (bursts.input, Some(bursts.lane));
    if id == sw_jobs::bursts::COMPUTE {
        let what = "Compute waiting bursts".to_owned();
        return Some((what.clone(), Box::pin(started(api, on, bursts.settings.into(), what))));
    }
    let settings = sw_jobs::bursts::changed(bursts.settings, id, presets)?;
    let what = "New bursts settings".to_owned();
    Some((what.clone(), Box::pin(started(api, on, settings.into(), what))))
}

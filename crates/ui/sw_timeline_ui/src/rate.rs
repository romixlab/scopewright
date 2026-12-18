//! The rate of an events lane from its menu (TL-17). Any events lane's menu (bursts, decoded frames, edges, log lines)
//! offers Analyse ▸ Rate: the events are counted per window in the background and show as a series lane, a count per
//! window. That lane's own menu holds the window and the step, each ticked where it holds, and Remove; a change counts
//! them again and keeps the filter an agent set. What the menu offers is `sw_jobs::rate`; this module only sends the
//! chosen command.

use crate::analyse::{Call, Done};
use sw_api::sw_session_api::{RateInfoOwned, RateSettingsOwned};
use sw_api_types::TrackRef;
use sw_panels::Api;

/// The command of entry `id` of the lane of `rate`, said in words, as a call to send.
pub(crate) fn command(api: Api, rate: &RateInfoOwned, id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::rate::REMOVE {
        return Some(removed(api, rate.input));
    }
    let settings = sw_jobs::rate::changed(&rate.settings, id)?;
    let what = "New rate settings".to_owned();
    Some((what.clone(), Box::pin(count(api, rate.input, settings, what))))
}

/// Counts the events of track `input` with the default settings, said in words, as a call to send.
pub(crate) fn begin(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Rate".to_owned();
    (what.clone(), Box::pin(count(api, input, RateSettingsOwned::DEFAULT, what)))
}

/// Counts the events of `input` with `settings`.
async fn count(api: Api, input: TrackRef, settings: RateSettingsOwned, what: String) -> Done {
    let result = api.session().count_rate(&api.cx(), input, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Drops the rate of track `input`, said in words, as a call to send.
pub(crate) fn removed(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Remove rate".to_owned();
    (what.clone(), Box::pin(remove(api, input, what)))
}

/// Drops the rate of `input`.
async fn remove(api: Api, input: TrackRef, what: String) -> Done {
    let result = api.session().drop_rate(&api.cx(), input).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

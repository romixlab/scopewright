//! The bursts of a series lane from its menu (TL-15). Any series lane's menu offers Analyse ▸ Bursts: the bursts are
//! found in the background and show as an events lane right under the series, a span per burst. That lane's own menu
//! holds the thresholds, each ticked where it holds, the named presets of the app's settings and Remove; a change
//! finds them again.
//!
//! An entry that would give settings the session refuses stays in its menu, off, saying why. What the menu offers is
//! `sw_jobs::bursts`; this module only sends the chosen command.

use crate::analyse::{Call, Done};
use sw_api::sw_session_api::{BurstsInfo, BurstsPresetOwned, BurstsSettings};
use sw_api_types::TrackRef;
use sw_panels::Api;

/// The command of entry `id` of the lane of `bursts`, said in words, as a call to send.
pub(crate) fn command(api: Api, bursts: &BurstsInfo, presets: &[BurstsPresetOwned], id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::bursts::REMOVE {
        return Some(removed(api, bursts.input));
    }
    let settings = sw_jobs::bursts::changed(bursts.settings, id, presets)?;
    let what = "New bursts settings".to_owned();
    Some((what.clone(), Box::pin(find(api, bursts.input, settings, what))))
}

/// Finds the bursts of series track `input` with the default settings, said in words, as a call to send.
pub(crate) fn begin(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Bursts".to_owned();
    (what.clone(), Box::pin(find(api, input, BurstsSettings::DEFAULT, what)))
}

/// Finds the bursts of `input` with `settings`.
async fn find(api: Api, input: TrackRef, settings: BurstsSettings, what: String) -> Done {
    let result = api.session().find_bursts(&api.cx(), input, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Drops the bursts of track `input`, said in words, as a call to send.
pub(crate) fn removed(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Remove bursts".to_owned();
    (what.clone(), Box::pin(remove(api, input, what)))
}

/// Drops the bursts of `input`.
async fn remove(api: Api, input: TrackRef, what: String) -> Done {
    let result = api.session().drop_bursts(&api.cx(), input).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

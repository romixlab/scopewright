//! The operators of a series lane from its menu (TL-283). Operators ▸ Split channels makes a track of each channel of
//! any series of several (a sound, an ADC, a pair of currents), saved with the project; the tracks of a recording grow
//! with it. Such a track's own menu holds Compute for the runs placed on its input later (TL-244) and Remove. What the
//! menus offer is `sw_jobs::operator`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, Done, compute_or_remove};
use sw_api::Caller;
use sw_api::sw_analyses_api::{Analyses as _, OperatorInfoOwned};
use sw_api_types::TrackRef;

/// The call that splits series track `input` into a track per channel, said in words, as a call to send.
pub(crate) fn split(api: Caller, input: TrackRef) -> (String, Call) {
    let what = "Split channels".to_owned();
    let call = async move {
        let result = api.session().analyses().split(&api.cx(), input).await;
        Done::Sent {
            what: "Split channels".to_owned(),
            result: result.map(drop).map_err(|e| e.to_string()),
        }
    };
    (what, Box::pin(call))
}

/// The command of entry `id` of the lane of `found`, said in words, as a call to send.
pub(crate) fn command(api: Caller, found: &OperatorInfoOwned, id: &str) -> Option<(String, Call)> {
    let ids = [sw_jobs::operator::COMPUTE, sw_jobs::operator::REMOVE];
    let on = (found.input, found.lane, found.settings.clone().into());
    compute_or_remove(api, (Analysis::Operator, ids), on, id)
}

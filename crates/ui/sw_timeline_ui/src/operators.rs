//! The operators of a series lane from its menu (TL-283). Operators ▸ Split channels makes a track of each channel of
//! any series of several (a sound, an ADC, a pair of currents), saved with the project; the tracks of a recording grow
//! with it. The entries below it compute: of the lane alone, its absolute value, derivative or integral, or of the lane and
//! another series picked from a list, their sum, difference, product or ratio. Scale and offset asks for its two numbers
//! first (module `scale`). Such a track's own menu holds Compute for the runs placed on its input later (TL-244) and Remove. What the
//! menus offer is `sw_jobs::operator`; this module only sends the chosen command.

use crate::analysis_calls::{Analysis, Call, Done, compute_or_remove};
use sw_api::Caller;
use sw_api::sw_analyses_api::{Analyses as _, Operator, OperatorInfoOwned};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Store;

/// The call of entry `id` of the lane of `track` that makes a track with an operator, or one per channel; `None` for
/// another entry's id, or where `track` is no series.
pub(crate) fn start(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    if id == sw_jobs::operator::SPLIT {
        return Some(split(api, sw_jobs::operator::series_of(store, track)?));
    }
    let operator = sw_jobs::operator::chosen(id)?;
    Some(made(api, sw_jobs::operator::series_of(store, track)?, operator))
}

/// The call that makes a track of series track `input` with `operator`, said in words, as a call to send.
pub(crate) fn made(api: Caller, input: TrackRef, operator: Operator) -> (String, Call) {
    let what = name(operator).to_owned();
    let call = {
        let what = what.clone();
        async move { Done::Sent { what, result: make(&api, input, operator).await } }
    };
    (what, Box::pin(call))
}

/// `operator` in the words of its entry.
const fn name(operator: Operator) -> &'static str {
    match operator {
        Operator::Sum(_) => "Sum",
        Operator::Difference(_) => "Difference",
        Operator::Product(_) => "Product",
        Operator::Ratio(_) => "Ratio",
        Operator::Scale { .. } => "Scale and offset",
        Operator::Absolute => "Absolute value",
        Operator::Derivative => "Derivative",
        Operator::Integral => "Integral",
        Operator::Channel(_) | Operator::Unknown(_) => "Operator",
    }
}

/// Sends the command that makes a track of `input` with `operator`.
async fn make(api: &Caller, input: TrackRef, operator: Operator) -> Result<(), String> {
    let (cx, session) = (api.cx(), api.session());
    let analyses = session.analyses();
    let result = match operator {
        Operator::Sum(second) => analyses.sum(&cx, input, second).await,
        Operator::Difference(second) => analyses.difference(&cx, input, second).await,
        Operator::Product(second) => analyses.product(&cx, input, second).await,
        Operator::Ratio(second) => analyses.ratio(&cx, input, second).await,
        Operator::Scale { factor, offset } => analyses.scale(&cx, input, factor, offset).await,
        Operator::Absolute => analyses.absolute(&cx, input).await,
        Operator::Derivative => analyses.derivative(&cx, input).await,
        Operator::Integral => analyses.integral(&cx, input).await,
        Operator::Channel(_) | Operator::Unknown(_) => return Err("the menu makes no such track".to_owned()),
    };
    result.map(drop).map_err(|e| e.to_string())
}

/// The call that splits series track `input` into a track per channel, said in words, as a call to send.
fn split(api: Caller, input: TrackRef) -> (String, Call) {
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

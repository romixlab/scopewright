//! The filter tracks of an events lane (TL-263): the events whose field is in a range, such as CAN frames of an ID
//! range, as a lane of their own under it. Only the command `session.analyses.start` makes one, as it names the field
//! and its range; the lane's own menu says what it passes and holds Compute for the runs placed on the events track
//! later (TL-244) and Remove. What the menu offers is `sw_jobs::filter`; this module only sends the chosen command.

use crate::analyse::{Analysis, Call, removed, started};
use sw_api::Caller;
use sw_api::sw_session_api::FilterInfoOwned;

/// The command of entry `id` of the lane of `filter`, said in words, as a call to send.
pub(crate) fn command(api: Caller, filter: &FilterInfoOwned, id: &str) -> Option<(String, Call)> {
    if id == sw_jobs::filter::REMOVE {
        return Some(removed(api, Analysis::Filter, (filter.input, filter.lane)));
    }
    if id == sw_jobs::filter::COMPUTE {
        let what = "Compute waiting filters".to_owned();
        let on = (filter.input, Some(filter.lane));
        return Some((what.clone(), Box::pin(started(api, on, filter.settings.clone().into(), what))));
    }
    None
}

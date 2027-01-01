//! "Show large" in the menu of a lane whose track says an orientation: opens the view that shows its model large (TL-385).

use crate::analysis_calls::{Call, opened};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use sw_api::Caller;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_commands::Commands;
use sw_turns::{NoConvention, ORIENTATION_VIEW};

/// The id of the entry.
const SHOW_LARGE: &str = "orientation.large";
/// Its label.
const LABEL: &str = "Show large";

/// The entries of `rest` in a lane's menu, before them "Show large" where the track says an orientation.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries: Vec<LaneAction> = entry(&commands, lane).into_iter().collect();
        entries.extend(rest(lane));
        entries
    })
}

/// The entry for `lane`: off where its convention cannot be used, `None` where its numbers say no orientation.
fn entry(commands: &Commands, lane: LaneTrack) -> Option<LaneAction> {
    let off = match commands.convention_of(commands.focused(), lane.track)? {
        _ if lane.project.is_some() => Some("The lane is of a compared project: open that one to show its model large".to_owned()),
        Ok(_) => None,
        Err(why @ (NoConvention::Unusable(_) | NoConvention::Store(_))) => Some(why.to_string()),
        Err(NoConvention::NoTrack | NoConvention::NotSaid) => return None,
    };
    Some(LaneAction {
        id: SHOW_LARGE.to_owned(),
        label: LABEL.to_owned(),
        hover: "Opens a view with the model of this lane large. It turns with the pointer over the lane, else with the playhead".to_owned(),
        off,
        ..LaneAction::default()
    })
}

/// The call that opens the view on `track` for entry `id`; `None` for another entry, or a track no recording of `store` holds.
pub(crate) fn view(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    if id != SHOW_LARGE {
        return None;
    }
    let run = sw_jobs::runs_over(store, track).pop()?;
    Some(opened(api, ORIENTATION_VIEW, WidgetSourceOwned::Track(TrackRef { run, track }), LABEL))
}

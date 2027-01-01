//! What the menu of a lane offers for the orientation its track says: "Show large" opens the view that shows its model large (TL-385),
//! "Find orientation from the data" opens it with the search for what the numbers mean (TL-386).

use crate::analysis_calls::{Call, opened};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use sw_api::Caller;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_commands::Commands;
use sw_turns::{NoConvention, NoSearch, ORIENTATION_VIEW};

/// The id of the entry that shows the model large.
const SHOW_LARGE: &str = "orientation.large";
/// Its label.
const LABEL: &str = "Show large";
/// The id of the entry that looks for what the numbers mean.
pub(crate) const FIND: &str = "orientation.find";
/// Its label.
const FIND_LABEL: &str = "Find orientation from the data\u{2026}";

/// The entries of `rest` in a lane's menu, before them those of its orientation.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let own = [entry(&commands, lane), find_entry(&commands, lane)];
        let mut entries: Vec<LaneAction> = own.into_iter().flatten().collect();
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

/// The entry that looks for what the numbers of `lane` mean: off where what the project keeps cannot be used, `None` where they can be
/// no orientation.
fn find_entry(commands: &Commands, lane: LaneTrack) -> Option<LaneAction> {
    let off = match commands.may_find_orientation(commands.focused(), lane.track)? {
        Err(NoSearch::Numbers(_) | NoSearch::Convention(NoConvention::NoTrack)) => return None,
        _ if lane.project.is_some() => Some("The lane is of a compared project: open that one to look at its data".to_owned()),
        Ok(()) => None,
        Err(why) => Some(why.to_string()),
    };
    Some(LaneAction {
        id: FIND.to_owned(),
        label: FIND_LABEL.to_owned(),
        hover: "Compares each meaning its numbers may have with the accelerometer and the gyroscope of the same device. It opens the \
                large view, where you pick one of the answers; nothing changes before"
            .to_owned(),
        off,
        ..LaneAction::default()
    })
}

/// The call that opens the view on `track` for entry `id`; `None` for another entry, or a track no recording of `store` holds.
pub(crate) fn view(api: Caller, store: &Store, (track, id): (TrackId, &str)) -> Option<(String, Call)> {
    let what = match id {
        SHOW_LARGE => LABEL,
        FIND => FIND_LABEL,
        _ => return None,
    };
    let run = sw_jobs::runs_over(store, track).pop()?;
    Some(opened(api, ORIENTATION_VIEW, WidgetSourceOwned::Track(TrackRef { run, track }), what))
}

//! The band of uncertainty in a lane's menu (TL-387): an entry that names its source with the numbers, and turns it on or off.

use crate::analysis_calls::{Call, Done};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use sw_api::Caller;
use sw_api::sw_session_api::{Bands as _, Session as _};
use sw_api_types::TrackId;
use sw_commands::Commands;
use sw_jobs::bands::{Band, NO_SOURCE};

/// What the entry is called.
const ENTRY: &str = "Uncertainty band";
/// The id of the entry while the band is off: it turns it on.
const SHOW: &str = "uncertainty.show";
/// The id of the entry while the band is on: it turns it off.
const HIDE: &str = "uncertainty.hide";
/// Why a band with a source is not drawn.
// TODO(TL-387): hand the source to the lane and drop this reason, once the timeline of eventfull draws a band under a curve
const NOT_DRAWN: &str = "The timeline cannot draw a band yet. The uncertainty of each value shows in the Inspector and in an export";
/// Why the switch is off on a lane of another project.
const COMPARED: &str = "The lane is of a compared project: its band is turned on and off in its own window";

/// The entries of `rest` in a lane's menu and after them the switch of its band, in the project that `commands` shows.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        entries.push(if lane.project.is_some() {
            LaneAction {
                off: Some(COMPARED.to_owned()),
                checked: None,
                ..entry(None, true)
            }
        } else {
            let (band, shows) = commands.band_of(lane.track);
            entry(band.as_ref(), shows)
        });
        entries
    })
}

/// The switch of `band`, which is on where it `shows`; off with the reason for a lane without one.
fn entry(band: Option<&Band>, shows: bool) -> LaneAction {
    let about = "Draws how far off the values may be as a band around the curve";
    LaneAction {
        id: if shows { HIDE } else { SHOW }.to_owned(),
        label: ENTRY.to_owned(),
        hover: band.map_or_else(|| about.to_owned(), |band| format!("{about}. {}", band.words)),
        off: Some(if band.is_some() { NOT_DRAWN } else { NO_SOURCE }.to_owned()),
        checked: Some(shows && band.is_some()),
        ..LaneAction::default()
    }
}

/// Whether the entry `id` turns the band on; `None` for another entry.
fn read_id(id: &str) -> Option<bool> {
    match id {
        SHOW => Some(true),
        HIDE => Some(false),
        _ => None,
    }
}

/// The command of the entry `chosen`, said in words, as a call to send; `None` for another entry.
pub(crate) fn command(api: Caller, chosen: &LaneActionChosen) -> Option<(String, Call)> {
    let (shows, track) = (read_id(&chosen.id)?, chosen.track.track);
    Some((ENTRY.to_owned(), Box::pin(sent(api, track, shows))))
}

async fn sent(api: Caller, track: TrackId, shows: bool) -> Done {
    let result = api.session().bands().show(&api.cx(), track, shows).await;
    Done::Sent {
        what: ENTRY.to_owned(),
        result: result.map_err(|error| error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{NO_SOURCE, NOT_DRAWN, entry, read_id};
    use sw_api_types::TrackId;
    use sw_jobs::bands::{Band, UncertaintyFrom};

    fn band() -> Band {
        Band {
            from: UncertaintyFrom::Spread(TrackId(4)),
            words: "One standard deviation".to_owned(),
        }
    }

    #[test]
    fn the_entry_names_the_source_and_turns_the_band_the_other_way() {
        let on = entry(Some(&band()), true);
        assert_eq!((on.checked, read_id(&on.id)), (Some(true), Some(false)));
        assert!(on.hover.contains("One standard deviation"), "{}", on.hover);
        let off = entry(Some(&band()), false);
        assert_eq!((off.checked, read_id(&off.id)), (Some(false), Some(true)));
        assert_eq!(off.off.as_deref(), Some(NOT_DRAWN));
    }

    #[test]
    fn a_lane_without_a_source_says_so() {
        let none = entry(None, true);
        assert_eq!((none.checked, none.off.as_deref()), (Some(false), Some(NO_SOURCE)));
        assert_eq!(read_id("look.plain"), None);
    }
}

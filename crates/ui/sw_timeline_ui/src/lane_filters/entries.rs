//! The filter in a lane's menu (TL-380): the entry that opens its field, the matches before and after the cursor, a track of the
//! matches, and the way to take it off. Analyse ▸ Filter, an entry of the analyses, opens the same field for a new track (TL-265).
//! Every entry shows; one that cannot be used says why.

use super::given::NoMatches;
use super::known::{Goal, Known};
use super::{Lane, Lanes};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use eventfull_view::Direction;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_jobs::filter::FILTER;
use sw_lane_filter::NotFilterable;

/// The entry that opens the field.
pub(super) const EDIT: &str = "lane_filter.edit";
const NEXT: &str = "lane_filter.next";
const PREVIOUS: &str = "lane_filter.previous";
const KEEP: &str = "lane_filter.keep";
/// The entry that takes the filter off; the cross on the lane's head does the same.
pub(super) const OFF: &str = "lane_filter.off";
/// The submenu of what is done with the matches.
const MATCHES: &str = "Matches";

const COMPARED: &str = "The lane is of a compared project: filter it in its own window";
const NO_FILTER: &str = "The lane has no filter: Filter... sets one";
const READING: &str = "What the lane can be filtered by is still being read";

/// What an entry asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    /// The field, for this.
    Edit(Goal),
    Jump(Direction),
    Keep,
    Off,
}

/// What the entry `id` asks for; `None` for an entry of something else.
pub(super) fn read_id(id: &str) -> Option<Asked> {
    Some(match id {
        EDIT => Asked::Edit(Goal::Dim),
        FILTER => Asked::Edit(Goal::Track),
        NEXT => Asked::Jump(Direction::Forward),
        PREVIOUS => Asked::Jump(Direction::Backward),
        KEEP => Asked::Keep,
        OFF => Asked::Off,
        _ => return None,
    })
}

/// The entries of `rest` in a lane's menu and after them those of its filter, one of `lanes`. Analyse ▸ Filter of `rest` is off
/// where the events have no field for it.
pub(super) fn on_lanes((known, lanes): (Known, Lanes), commands: Commands, rest: Option<LaneActions>) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest.as_ref().map(|rest| rest(lane)).unwrap_or_default();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.id == FILTER && entry.off.is_none()) {
            entry.off = no_track((&known, &lanes), lane);
        }
        let filter = lanes.of(lane);
        entries.extend(offered(filter.as_ref(), &Offs::of((&known, &lanes, &commands), lane, filter.as_ref())));
        entries
    })
}

/// Why no filter track is made of `lane`, whose items are events.
fn no_track((known, lanes): (&Known, &Lanes), lane: LaneTrack) -> Option<String> {
    if lane.project.is_some() {
        return Some(COMPARED.to_owned());
    }
    // as [Offs::of_fields]: only an open menu is worth a read
    if !lanes.is_menu_open() {
        return Some(READING.to_owned());
    }
    match known.of(lane.track, Goal::Track) {
        None => Some(READING.to_owned()),
        Some(offered) => offered.err().map(|why| why.to_string()),
    }
}

/// Why entries of a lane are off.
#[derive(Debug, Default)]
struct Offs {
    edit: Option<String>,
    keep: Option<String>,
    jumps: NoMatches,
}

impl Offs {
    fn of((known, lanes, commands): (&Known, &Lanes, &Commands), lane: LaneTrack, filter: Option<&Lane>) -> Self {
        let (edit, keep) = Self::of_fields((known, lanes, commands), lane, filter);
        Self { edit, keep, jumps: lanes.no_matches(lane) }
    }

    /// Why the field does not open, and why no track is made of the matches.
    fn of_fields(
        (known, lanes, commands): (&Known, &Lanes, &Commands),
        lane: LaneTrack,
        filter: Option<&Lane>,
    ) -> (Option<String>, Option<String>) {
        if lane.project.is_some() {
            return (Some(COMPARED.to_owned()), Some(COMPARED.to_owned()));
        }
        if sw_chart_tracks::holds_samples(commands.captures().store(), lane.track) {
            return (Some(NotFilterable::Series.to_string()), None);
        }
        // every head asks for its entries with every frame: only a menu that shows them is worth a read
        if !lanes.is_menu_open() {
            return (None, Some(READING.to_owned()));
        }
        match (known.of(lane.track, Goal::Dim), filter) {
            // the field opens at once and waits there
            (None, _) => (None, Some(READING.to_owned())),
            (Some(Err(why)), _) => (Some(why.to_string()), None),
            (Some(Ok(_)), None) => (None, None),
            (Some(Ok(offered)), Some(filter)) => {
                let keep = commands.filter_as_track(&offered.fields, &filter.state.text);
                (None, keep.err().map(str::to_owned))
            }
        }
    }
}

/// The entries of a lane with the filter `filter`.
fn offered(filter: Option<&Lane>, offs: &Offs) -> [LaneAction; 5] {
    let none = filter.is_none().then(|| NO_FILTER.to_owned());
    let edit = match filter {
        Some(filter) => format!("Changes the filter {}. What does not match is dimmed", filter.state.text),
        None => {
            "Dims what does not match on this lane, by the fields of its items. It makes no track and is saved with the project".to_owned()
        }
    };
    let of_matches = |id: &str, label: &str, hover: &str, off: Option<String>| LaneAction {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: none.clone().or(off),
        menu: vec![MATCHES.to_owned()],
        ..LaneAction::default()
    };
    [
        LaneAction {
            id: EDIT.to_owned(),
            label: "Filter...".to_owned(),
            hover: edit,
            off: offs.edit.clone(),
            ..LaneAction::default()
        },
        of_matches(NEXT, "Next match", "Goes to the first match after the cursor", offs.jumps.next.clone()),
        of_matches(PREVIOUS, "Previous match", "Goes to the last match before the cursor", offs.jumps.previous.clone()),
        of_matches(
            KEEP,
            "Keep only matches as a new track",
            "Copies the matches to a track of their own, which stays as the filter was. This lane stays as it is",
            offs.keep.clone(),
        ),
        of_matches(OFF, "Take the filter off", "Shows the whole lane as it is again", None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::TrackId;
    use sw_lane_filter::LaneState;

    fn filter() -> Lane {
        let state = LaneState {
            text: "id == 0x123".into(),
            result: None,
            is_slow: false,
            fault: None,
        };
        Lane { track: TrackId(1), state, is_refused: false }
    }

    #[test]
    fn without_a_filter_only_the_field_opens() {
        let entries = offered(None, &Offs::default());
        let on: Vec<_> = entries.iter().filter(|entry| entry.off.is_none()).map(|entry| entry.id.as_str()).collect();
        assert_eq!(on, [EDIT]);
        assert!(entries[1..].iter().all(|entry| entry.off.as_deref() == Some(NO_FILTER)), "{entries:?}");
    }

    #[test]
    fn a_filter_that_no_track_takes_says_so_at_its_entry_alone() {
        let offs = Offs { keep: Some("why".to_owned()), ..Offs::default() };
        let entries = offered(Some(&filter()), &offs);
        let off: Vec<_> = entries.iter().filter_map(|entry| Some((entry.id.as_str(), entry.off.as_deref()?))).collect();
        assert_eq!(off, [(KEEP, "why")]);
        assert!(entries[0].hover.contains("id == 0x123"), "{}", entries[0].hover);
    }

    #[test]
    fn a_jump_without_a_match_says_why_on_its_side_alone() {
        let jumps = NoMatches { next: Some("none after".to_owned()), previous: None };
        let entries = offered(Some(&filter()), &Offs { jumps, ..Offs::default() });
        let off: Vec<_> = entries.iter().filter_map(|entry| Some((entry.id.as_str(), entry.off.as_deref()?))).collect();
        assert_eq!(off, [(NEXT, "none after")]);
    }

    #[test]
    fn each_entry_is_read_back_and_no_other() {
        let entries = offered(None, &Offs::default());
        assert!(entries.iter().all(|entry| read_id(&entry.id).is_some()), "{entries:?}");
        assert_eq!(read_id(FILTER), Some(Asked::Edit(Goal::Track)), "the analyses' entry opens the field");
        for id in ["filter.compute", "lane_filter.", "look.plain", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }
}

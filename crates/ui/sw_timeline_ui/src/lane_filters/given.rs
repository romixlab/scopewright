//! What the timeline is given of the filters, and what it says of them: the one module of this crate that names the lane filters
//! of `eventfull_timeline`. Their results are made in `sw_lane_filter`.

use super::Lane;
use eventfull_timeline::widget::{FilterState, MatchCount, Timeline};
use eventfull_view::Direction;
use std::collections::BTreeSet;
use sw_capture::eventfull_store::LaneTrack;

/// The lanes the timeline has a filter on.
#[derive(Debug, Default)]
pub(super) struct Given(BTreeSet<LaneTrack>);

/// What the timeline makes of the filter of a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// It dims what does not match.
    Dims,
    /// It draws the lane as without a filter.
    Refused,
    /// The items have other numbers since they were judged.
    Renumbered,
}

impl Given {
    /// Has `timeline` draw the filters `lanes` and no others, on every lane of their tracks that is of the project shown.
    pub(super) fn give(&mut self, timeline: &mut Timeline, lanes: &[Lane]) {
        if self.0.is_empty() && lanes.is_empty() {
            return;
        }
        let tracks = timeline.tracks().stored_tracks().map(|track| track.lane());
        let own: Vec<LaneTrack> = tracks.filter(|lane| lane.project.is_none()).collect();
        let mut now = BTreeSet::new();
        for lane in lanes {
            let Some(result) = &lane.state.result else { continue };
            for on in own.iter().filter(|own| own.track == lane.track) {
                timeline.set_filter(*on, Some(result.drawn.clone()));
                now.insert(*on);
            }
        }
        for gone in self.0.difference(&now) {
            timeline.set_filter(*gone, None);
        }
        self.0 = now;
    }

    /// What `timeline` made of the filter of `lane`, once it was given one.
    pub(super) fn shown(&self, timeline: &Timeline, lane: &Lane) -> Shown {
        let states = self.0.iter().filter(|on| on.track == lane.track);
        let mut shown = Shown::Dims;
        for state in states.filter_map(|on| timeline.filter_state(*on)) {
            match state {
                FilterState::Refused(_) => return Shown::Refused,
                FilterState::Shown(MatchCount::Items { is_renumbered: true, .. }) => shown = Shown::Renumbered,
                FilterState::Shown(_) => {}
            }
        }
        shown
    }
}

/// Goes to the match of `lane` next to the cursor.
///
/// # Errors
///
/// Why there is none, in words.
pub(super) fn jump(timeline: &mut Timeline, lane: LaneTrack, to: Direction) -> Result<(), String> {
    timeline.jump_to_match(lane, to).map_err(|why| why.to_string())
}

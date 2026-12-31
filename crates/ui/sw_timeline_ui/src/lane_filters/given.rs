//! What the timeline is given of the filters, and what it says of them: the one module of this crate that names the lane filters
//! of `eventfull_timeline`. Their results are made in `sw_lane_filter`.

use super::Lane;
use eventfull_timeline::widget::Timeline;
use eventfull_view::filter::{FilterState, MatchCount};
use eventfull_view::{Direction, ViewState};
use std::collections::{BTreeMap, BTreeSet};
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

    /// Why each lane has no match to go to from the cursor of `view`. It may read items: ask it as a menu opens, not with every
    /// frame.
    pub(super) fn no_matches(&self, timeline: &mut Timeline, view: &ViewState) -> BTreeMap<LaneTrack, NoMatches> {
        let mut why = |lane, to| timeline.find_match(view, lane, to).err().map(|why| why.to_string());
        let lanes = self.0.iter();
        lanes
            .map(|lane| {
                (
                    *lane,
                    NoMatches {
                        next: why(*lane, Direction::Forward),
                        previous: why(*lane, Direction::Backward),
                    },
                )
            })
            .collect()
    }
}

/// Why a lane has no match to go to, in words; `None` where there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct NoMatches {
    pub(super) next: Option<String>,
    pub(super) previous: Option<String>,
}

/// Moves the cursor of `view` to the match of `lane` next to it, and brings it into view.
///
/// # Errors
///
/// Why there is none, in words.
pub(super) fn jump((timeline, view): (&mut Timeline, &mut ViewState), lane: LaneTrack, to: Direction) -> Result<(), String> {
    timeline.jump_to_match(view, lane, to).map(drop).map_err(|why| why.to_string())
}

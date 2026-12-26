//! The lanes a link or an agent shows come on screen (AI-28): hidden ones show again, folded groups that hold them open,
//! and the lanes scroll until the first of them is whole in the view.
//!
//! Where a lane is off screen is known by its place in the list alone, so the lanes scroll towards it a part of the view a
//! frame, and by its exact distance once it shows.

use crate::drawn::Drawn;
use eventfull_timeline::widget::Timeline;
use eventfull_view::lanes::{Entry, Fold, Lanes};
use eventfull_view::{GroupKeyOwned, LayoutOwned, Orientation};
use sw_api::sw_api_types::TrackRef;
use sw_api::sw_api_types::ww_si::Count;
use sw_api::sw_api_types::ww_si::units::Item;
use sw_capture::eventfull_store::{LaneTrack, Store, Tracks};

/// Most frames a lane is looked for.
const FRAMES_MAX: Count<Item, u16> = Count::new(240);
/// The part of the view one frame scrolls while the lane is off screen: less than all of it, as pinned lanes cover some.
const SCROLLED_PART: f32 = 0.5;

/// Lanes on their way on screen.
#[derive(Debug)]
pub(super) struct Bring {
    /// Each track in its run and project, the one scrolled to first.
    lanes: Vec<LaneTrack>,
    /// How far the lanes were scrolled and where that lane was in the last frame.
    last: Option<(f32, Option<egui::Rect>)>,
    /// The frames drawn since.
    frames: Count<Item, u16>,
}

impl Bring {
    /// Brings the lanes of `tracks`, of `store`, on screen; `None` for no track.
    pub(super) fn new(tracks: &[TrackRef], store: &Store) -> Option<Self> {
        if tracks.is_empty() {
            return None;
        }
        // a compared project's tracks may have lanes of their own
        let state = store.project().state();
        let project_of = |track: &TrackRef| state.puts.iter().find(|(at, _)| at.run == track.run).and_then(|(_, put)| put.from);
        let lanes = tracks.iter().map(|track| LaneTrack {
            track: track.track,
            project: project_of(track),
            run: Some(track.run),
        });
        Some(Self { lanes: lanes.collect(), last: None, frames: Count::new(0) })
    }

    /// Goes on after `drawn` was drawn; whether another frame is needed.
    pub(super) fn step(&mut self, drawn: &mut Drawn) -> bool {
        self.frames = self.frames.saturating_add(Count::new(1));
        if self.frames > FRAMES_MAX {
            return false;
        }
        let mut is_opened = false;
        for lane in &self.lanes {
            is_opened |= open(&drawn.timeline, &mut drawn.layout, *lane);
        }
        if is_opened {
            self.last = None;
            return true;
        }
        let Some((at, lane)) = self.lanes.first().and_then(|first| listed(&drawn.timeline, *first)) else {
            // the list may not have the track yet
            return true;
        };
        let rect = drawn.timeline.lane_rect(lane);
        let now = (drawn.timeline.lane_scroll(), rect);
        // at rest: it is in the view, or the lanes end
        if self.last.replace(now) == Some(now) {
            return false;
        }
        let across = |rect: egui::Rect| match drawn.layout.arrangement.orientation {
            Orientation::Horizontal => rect.y_range(),
            Orientation::Vertical => rect.x_range(),
        };
        let by = match rect {
            Some(rect) => outside(across(rect), free(&drawn.timeline, across(drawn.lanes_area), across)),
            None => drawn.timeline.lanes_view_px() * SCROLLED_PART * towards(&drawn.timeline, at),
        };
        if by != 0.0 {
            drawn.timeline.scroll_lanes(by);
        }
        true
    }
}

/// Whether the lane `own` draws the track `asked` for in its run: its own lane, or one of all runs or projects.
fn draws(own: LaneTrack, asked: LaneTrack) -> bool {
    own.track == asked.track && (own.run.is_none() || own.run == asked.run) && (own.project.is_none() || own.project == asked.project)
}

/// How close the lane `own` is to `asked`, the smallest the closest: the track's own before a graph of its numbers.
fn distance(own: LaneTrack, asked: LaneTrack) -> (bool, bool, bool) {
    (own.run.is_none(), own.project.is_none(), own.track != asked.track)
}

/// The one of `lanes` that draws `asked`, the first of the closest to it; `tracks` tell what a graph is of.
fn closest(tracks: &Tracks, lanes: impl Iterator<Item = LaneTrack>, asked: LaneTrack) -> Option<LaneTrack> {
    lanes.filter(|own| draws(tracks.track_of(*own), asked)).min_by_key(|own| distance(*own, asked))
}

/// The lanes that scroll, in order.
fn scrolled(lanes: &Lanes) -> impl Iterator<Item = &Entry> {
    lanes.groups.iter().flat_map(|group| &group.entries)
}

/// The pinned lanes, then those that scroll.
fn entries(lanes: &Lanes) -> impl Iterator<Item = &Entry> {
    lanes.groups.iter().flat_map(|group| &group.pinned).chain(scrolled(lanes))
}

/// The lane listed that draws `asked`, itself or over its own, and its place among those that scroll; `None` there for a
/// pinned one.
fn listed(timeline: &Timeline, asked: LaneTrack) -> Option<(Option<usize>, LaneTrack)> {
    let (lanes, tracks) = (timeline.lanes(), timeline.tracks());
    let drawn = |entry: &Entry| match entry {
        Entry::Track { track, over, .. } => {
            closest(tracks, over.iter().map(|layer| layer.lane()).chain([*track]), asked).map(|own| (own, *track))
        }
        _ => None,
    };
    let (_, lane) = entries(lanes).filter_map(drawn).min_by_key(|(own, _)| distance(*own, asked))?;
    let at = scrolled(lanes).position(|entry| matches!(entry, Entry::Track { track, .. } if *track == lane));
    Some((at, lane))
}

/// Shows the lane `asked` for when `layout` hides it or folds what holds it; whether that changed the layout.
fn open(timeline: &Timeline, layout: &mut LayoutOwned, asked: LaneTrack) -> bool {
    let (lanes, tracks) = (timeline.lanes(), timeline.tracks());
    if listed(timeline, asked).is_some() {
        return false;
    }
    if let Some(hidden) = closest(tracks, lanes.hidden.iter().copied(), asked) {
        layout.lane_mut(hidden).hidden = false;
        return true;
    }
    let holds = |inside: &[LaneTrack]| closest(tracks, inside.iter().copied(), asked).is_some();
    let folded = entries(lanes).find_map(|entry| match entry {
        Entry::Group { key, collapsed: true, members, .. } if holds(members) => Some(key.clone()),
        Entry::Track { track, fold: Some(Fold { collapsed: true, hidden }), .. } if holds(hidden) => {
            Some(GroupKeyOwned::Under { track: track.track })
        }
        _ => None,
    });
    folded.is_some_and(|key| layout.set_collapsed(&key, false))
}

/// What of `area` the pinned lanes of `timeline` leave to the others.
fn free(timeline: &Timeline, area: egui::Rangef, across: impl Fn(egui::Rect) -> egui::Rangef) -> egui::Rangef {
    let pinned = timeline.lanes().groups.iter().flat_map(|group| &group.pinned);
    let ends = pinned.filter_map(|entry| match entry {
        Entry::Track { track, .. } => timeline.lane_rect(*track).map(|rect| across(rect).max),
        _ => None,
    });
    egui::Rangef::new(ends.fold(area.min, f32::max), area.max)
}

/// How far to scroll so that `lane` is inside `view`, from its start when it is the larger: positive towards later lanes.
fn outside(lane: egui::Rangef, view: egui::Rangef) -> f32 {
    if lane.min < view.min || lane.span() > view.span() {
        lane.min - view.min
    } else {
        (lane.max - view.max).max(0.0)
    }
}

/// The way to the lane at place `at` of those that scroll in `timeline`, by the lanes on screen: 1 to later ones, -1 to
/// earlier ones, 0 for a pinned one.
fn towards(timeline: &Timeline, at: Option<usize>) -> f32 {
    let Some(at) = at else { return 0.0 };
    let is_shown = |entry: &Entry| matches!(entry, Entry::Track { track, .. } if timeline.lane_rect(*track).is_some());
    match scrolled(timeline.lanes()).position(is_shown) {
        Some(first) if at < first => -1.0,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rangef;
    use sw_api::sw_api_types::{RunId, TrackId};

    #[test]
    fn a_lane_scrolls_no_further_than_it_has_to() {
        let view = Rangef::new(20.0, 120.0);
        assert_eq!(outside(Rangef::new(30.0, 60.0), view), 0.0, "it is in the view");
        assert_eq!(outside(Rangef::new(100.0, 150.0), view), 30.0, "its end sticks out");
        assert_eq!(outside(Rangef::new(-10.0, 30.0), view), -30.0, "its start does");
        assert_eq!(outside(Rangef::new(60.0, 200.0), view), 40.0, "larger than the view: from its start");
    }

    #[test]
    fn a_track_is_on_the_lane_of_its_run_else_on_the_one_of_all() {
        let run = |nonce| RunId { record: [1; 16], nonce };
        let lane = |run| LaneTrack { track: TrackId(7), project: None, run };
        let asked = lane(Some(run(1)));
        let closest = |lanes: &[LaneTrack]| closest(&Tracks::default(), lanes.iter().copied(), asked);
        assert_eq!(closest(&[lane(None), lane(Some(run(1)))]), Some(asked));
        assert_eq!(closest(&[lane(Some(run(2))), lane(None)]), Some(lane(None)));
        assert_eq!(closest(&[lane(Some(run(2)))]), None);
    }
}

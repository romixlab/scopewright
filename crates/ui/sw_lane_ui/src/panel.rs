//! What the lanes of one panel keep between two frames: the hand each has on the commands, and the clicks under way.

use crate::window::Slot;
use eventfull_timeline::small::LaneSource;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api::sw_layouts_api::PANEL_LANES_MAX;
use sw_capture::TrackId;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::{PanelLaneLink, PanelLaneTold};
use sw_panels::{LaneHost, Started};

/// The source of a lane without a track: the widget says why there is none and reads nothing.
const NOTHING: LaneSource = LaneSource { track: LaneTrack::of(TrackId(0)), field: None };

/// What one lane keeps.
pub(crate) struct Lane {
    pub(crate) link: Arc<PanelLaneLink>,
    /// What the commands were told last.
    pub(crate) told: Option<PanelLaneTold>,
    source: LaneSource,
}

impl Lane {
    fn new(host: &LaneHost) -> Self {
        let link = host.commands().panel_lane();
        let home = host.home().clone();
        // a panel whose device is quiet draws no frame by itself
        link.on_wanted(Arc::new(move || home.repaint()));
        Self { link, told: None, source: NOTHING }
    }

    /// What the widget draws: the number `field` of `track`, made anew only when it is another.
    pub(crate) fn source(&mut self, track: Option<LaneTrack>, field: Option<&str>) -> &LaneSource {
        let track = track.unwrap_or(NOTHING.track);
        if self.source.track != track || self.source.field.as_deref() != field {
            self.source = LaneSource { track, field: field.map(str::to_owned) };
        }
        &self.source
    }
}

/// A lane's place in its panel.
struct Place {
    /// The frame it was drawn in last.
    frame: u64,
    /// `None` while it is being drawn.
    lane: Option<Box<Lane>>,
}

/// What the lanes of one panel keep, held by its [LaneHost].
#[derive(Default)]
pub(crate) struct Panel {
    /// The frame a lane of it was drawn in last.
    frame: u64,
    lanes: BTreeMap<String, Place>,
    /// The moments the person asked to see, until the timeline shows them.
    pub(crate) shows: Started<()>,
    /// The window it was drawn in last, which stays for as long as one of its panels does.
    pub(crate) window: Option<Slot>,
}

impl Panel {
    /// Takes out what the lane `name` keeps, to draw it in `frame`. The lanes that were not drawn in the frame before
    /// leave the panel, and the commands with it. `None` for a new lane. One past [PANEL_LANES_MAX] is new in each frame.
    fn take(&mut self, name: &str, frame: u64) -> Option<Box<Lane>> {
        if self.frame != frame {
            let last = core::mem::replace(&mut self.frame, frame);
            self.lanes.retain(|_, place| place.frame == last);
        }
        if let Some(place) = self.lanes.get_mut(name) {
            place.frame = frame;
            return place.lane.take();
        }
        if self.lanes.len() < PANEL_LANES_MAX {
            self.lanes.insert(name.to_owned(), Place { frame, lane: None });
        }
        None
    }

    fn put(&mut self, name: &str, lane: Box<Lane>) {
        if let Some(place) = self.lanes.get_mut(name) {
            place.lane = Some(lane);
        }
    }
}

/// A panel's lanes behind their lock, which is never held while something is drawn.
pub(crate) struct Kept(Arc<Mutex<Panel>>);

impl Kept {
    pub(crate) fn of(host: &LaneHost) -> Self {
        Self(host.kept())
    }

    pub(crate) fn held(&self) -> MutexGuard<'_, Panel> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the lane `name` keeps, to draw it in `frame`: to be [put](Self::put) back.
    pub(crate) fn take(&self, host: &LaneHost, name: &str, frame: u64) -> Box<Lane> {
        let taken = self.held().take(name, frame);
        taken.unwrap_or_else(|| Box::new(Lane::new(host)))
    }

    pub(crate) fn put(&self, name: &str, lane: Box<Lane>) {
        self.held().put(name, lane);
    }
}

#[cfg(test)]
mod tests {
    use super::{PANEL_LANES_MAX, Panel};

    /// Which lanes the panel keeps after it drew `names` in `frame`.
    fn drawn(panel: &mut Panel, frame: u64, names: &[&str]) -> Vec<String> {
        for name in names {
            assert!(panel.take(name, frame).is_none(), "no lane was put back");
        }
        panel.lanes.keys().cloned().collect()
    }

    #[test]
    fn a_lane_not_drawn_in_a_frame_leaves_the_panel() {
        let mut panel = Panel::default();
        assert_eq!(drawn(&mut panel, 1, &["Current", "VBUS"]), ["Current", "VBUS"]);
        assert_eq!(drawn(&mut panel, 2, &["Current"]), ["Current", "VBUS"], "both were drawn in the frame before");
        assert_eq!(drawn(&mut panel, 3, &["Current"]), ["Current"]);
    }

    #[test]
    fn a_panel_drawn_again_after_a_while_keeps_its_lanes() {
        let mut panel = Panel::default();
        drawn(&mut panel, 1, &["Current", "VBUS"]);
        assert_eq!(drawn(&mut panel, 90, &["Current"]), ["Current", "VBUS"]);
    }

    #[test]
    fn no_more_lanes_are_kept_than_the_commands_list() {
        let mut panel = Panel::default();
        let names: Vec<_> = (0..=PANEL_LANES_MAX).map(|number| number.to_string()).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        assert_eq!(drawn(&mut panel, 1, &names).len(), PANEL_LANES_MAX);
    }
}

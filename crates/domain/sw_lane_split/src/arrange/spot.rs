//! Where lanes that a command moves go, in the terms of eventfull's own moves of dragged lanes.

use super::{Arranged, Form, PlaceAt, bank_view_id};
use eventfull_core::TrackId;
use eventfull_store::LaneTrack;
use eventfull_view::lanes::{Entry, Lanes};
use eventfull_view::reorder::{Beside, Home, Spot, move_lanes};
use eventfull_view::{LanePlaceOwned, LayoutOwned};

/// What the lanes moved come to sit in.
enum Sits {
    /// Each in what it sits in now.
    Own,
    /// Out of the pinned lanes, and else in what it sits in.
    Unpinned,
    /// In this.
    Home(Home),
}

/// What `lane` hangs under in `built`.
fn host(built: &Lanes, lane: LaneTrack) -> Option<LaneTrack> {
    built
        .groups
        .iter()
        .flat_map(|group| group.pinned.iter().chain(&group.entries))
        .find_map(|entry| match entry {
            Entry::Track { track, under: Some(under), .. } if *track == lane => Some(under.track),
            _ => None,
        })
}

impl Arranged<'_> {
    /// Writes the place of every lane into `layout`, the banks' too: one without a place stands before the other lanes.
    pub(super) fn complete(&self, layout: &mut LayoutOwned) {
        let here = Spot { home: Home::Path(Vec::new()), beside: Beside::Kept };
        move_lanes(layout, &self.infos, &[], &here);
        for bank in self.banks.iter().filter(|bank| bank.form == Form::Bank) {
            if layout.order.iter().all(|place| place.track != bank.track) {
                layout.order.insert(0, LanePlaceOwned { track: bank.track, project: None, group: None });
            }
        }
    }

    /// Puts the lanes of `tracks`, in this order, to `at`.
    pub(super) fn place(&self, layout: &mut LayoutOwned, tracks: &[TrackId], at: PlaceAt) {
        self.complete(layout);
        let lanes = |track: &TrackId| -> Vec<LaneTrack> {
            if self.is_bank(*track) {
                vec![LaneTrack::of(*track)]
            } else {
                self.lanes_of(*track).collect()
            }
        };
        let moved: Vec<LaneTrack> = tracks.iter().flat_map(lanes).collect();
        let Some(first) = moved.first() else { return };
        let (sits, beside) = self.goal(layout, &moved, at);
        // a lane that goes under what it is under already changes its place alone
        move_lanes(layout, &self.infos, &moved, &Spot { home: Home::Under(*first), beside });
        for lane in moved {
            self.settle(layout, lane, &sits);
        }
    }

    /// What the lanes `moved` to `at` come to sit in, and the lane they go next to.
    fn goal(&self, layout: &LayoutOwned, moved: &[LaneTrack], at: PlaceAt) -> (Sits, Beside) {
        let mut stay = layout.order.iter().map(LanePlaceOwned::lane).filter(|lane| !moved.contains(lane));
        match at {
            PlaceAt::First => (Sits::Own, stay.next().map_or(Beside::Kept, Beside::Before)),
            PlaceAt::Last => (Sits::Own, stay.last().map_or(Beside::Kept, Beside::After)),
            PlaceAt::Before(track) => match stay.find(|lane| lane.track == track) {
                Some(lane) => {
                    let (sits, lane) = self.beside(layout, moved, lane);
                    (sits, Beside::Before(lane))
                }
                None => (Sits::Own, Beside::Kept),
            },
            PlaceAt::After(track) => match stay.filter(|lane| lane.track == track).last() {
                Some(lane) => {
                    let (sits, lane) = self.beside(layout, moved, lane);
                    (sits, Beside::After(lane))
                }
                None => (Sits::Own, Beside::Kept),
            },
        }
    }

    /// What the lanes `moved` next to `lane` come to sit in, and the lane they stand beside there: what `lane` hangs under, unless
    /// they all hang there too.
    fn beside(&self, layout: &LayoutOwned, moved: &[LaneTrack], lane: LaneTrack) -> (Sits, LaneTrack) {
        if self.is_bank(lane.track) {
            let is_pinned = layout.view(&bank_view_id(lane.track)).and_then(|def| def.pinned) == Some(true);
            return (if is_pinned { Sits::Home(Home::Pinned) } else { Sits::Unpinned }, lane);
        }
        let built = self.built(layout);
        let mut lane = lane;
        // no lane hangs deeper than there are lanes
        for _ in 0..self.infos.len() {
            let Some(above) = host(&built, lane) else { break };
            if moved.iter().all(|moved| host(&built, *moved) == Some(above)) {
                return (Sits::Own, lane);
            }
            if moved.contains(&above) {
                break;
            }
            lane = above;
        }
        (Sits::Home(self.home(layout, lane)), lane)
    }

    /// What `lane`, which hangs under none, sits in.
    fn home(&self, layout: &LayoutOwned, lane: LaneTrack) -> Home {
        if layout.lane(lane).is_some_and(|def| def.pinned) {
            return Home::Pinned;
        }
        if let Some(group) = layout.groups.iter().find(|group| group.members.contains(&lane.track)) {
            return Home::Group(group.name.clone());
        }
        let place = layout.order.iter().find(|place| place.lane() == lane);
        if let Some(group) = place.and_then(|place| place.group.as_ref()) {
            return Home::Path(group.segments.clone());
        }
        let path = self.infos.iter().find(|info| info.lane() == lane).map_or(&[][..], |info| info.path.as_slice());
        let depth = path.len().saturating_sub(1).min(usize::from(layout.depth_max));
        Home::Path(path.get(..depth).unwrap_or_default().to_vec())
    }

    /// Has `lane`, which stands at its place, sit as `sits` says.
    fn settle(&self, layout: &mut LayoutOwned, lane: LaneTrack, sits: &Sits) {
        if self.is_bank(lane.track) {
            // it takes the group of the lane it follows
            let is_pinned = match sits {
                Sits::Own => return,
                Sits::Unpinned => false,
                Sits::Home(home) => *home == Home::Pinned,
            };
            layout.view_mut(&bank_view_id(lane.track)).pinned = Some(is_pinned);
            return;
        }
        let is_pinned = layout.lane(lane).is_some_and(|def| def.pinned);
        let hangs = host(&self.built(layout), lane).is_some();
        let home = match sits {
            Sits::Own => return,
            Sits::Unpinned => {
                if is_pinned {
                    layout.lane_mut(lane).pinned = false;
                }
                return;
            }
            Sits::Home(home) => home,
        };
        // one that sits there already keeps its settings, and one that hangs under another leaves it
        if hangs || *home != self.home(layout, lane) {
            move_lanes(layout, &self.infos, &[lane], &Spot { home: home.clone(), beside: Beside::Kept });
        }
    }
}

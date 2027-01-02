//! The lanes of plain numbers, such as those of an MCAP file (FILE-28) or the signals of a DBC file (CAN-6): each is a curve
//! in every layout that does not say how numbers draw. A layout kept before there were graphs, or made by an agent, says
//! nothing of it, and a number a message would then be a row of bars that tell no value (TL-378).

use eventfull_view::LayoutOwned;
use eventfull_view::numbers::LaneNumbers;
use std::collections::BTreeSet;
use sw_api::sw_api_types::eventfull_core::ItemsOwned;
use sw_can_items::{ITEMS_CRATE, SIGNAL_NUMBER_PATH, SIGNAL_QUANTITY_PATH};
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, Tracks};

/// The lanes looked at so far, so that what a person then chooses in a lane's menu stands.
#[derive(Debug, Default)]
pub(crate) struct Curves {
    /// The version of the tracks looked at last.
    version: Option<u64>,
    /// The tracks looked at.
    met: BTreeSet<LaneTrack>,
}

impl Curves {
    /// Has the lanes of plain numbers among `tracks` of `store` that are new draw as curves in `layout`; whether that changed it.
    /// What the layout says of a lane stands. Of all lanes it says [LaneNumbers::Items] also where nobody chose it: a layout from
    /// before there were graphs reads so, and so does a new one.
    pub(crate) fn follow(&mut self, (store, tracks): (&Store, &Tracks), layout: &mut LayoutOwned) -> bool {
        if self.version == Some(tracks.version()) || layout.numbers.graphs() {
            return false;
        }
        self.version = Some(tracks.version());
        let mut is_changed = false;
        for track in tracks.stored_tracks() {
            let lane = track.lane();
            if self.met.contains(&lane) {
                continue;
            }
            // a run that is not described yet is asked again with the next version
            let Some(is_number) = is_number(store, track) else { continue };
            self.met.insert(lane);
            if is_number && layout.lane(lane).is_none_or(|set| set.numbers == LaneNumbers::Auto) {
                layout.lane_mut(lane).numbers = LaneNumbers::Graphs;
                is_changed = true;
            }
        }
        is_changed
    }
}

/// Whether each item of `track` is a number and nothing else; `None` while `store` cannot tell.
fn is_number(store: &Store, track: &TrackFacts) -> Option<bool> {
    let described = store.described(track.run).ok()?;
    let (ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. }) = &described.track_by_id(track.id)?.items else {
        return Some(false);
    };
    let is_path = [SIGNAL_NUMBER_PATH, SIGNAL_QUANTITY_PATH].contains(&item.path.as_str());
    Some(is_path && item.krate.crate_id.as_str() == ITEMS_CRATE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::{Captures, EventsTrack, Tick, TrackHints};
    use sw_session_clock::SessionClock;

    /// A layout that nobody set says of every lane that it shows items, as one from before there were graphs.
    #[test]
    fn a_number_is_a_curve_in_a_new_layout_and_stays_items_where_its_lane_says_so() {
        let captures = Captures::in_memory(SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        capture.carry(&sw_can_items::ITEMS).expect("the run defines the type");
        let shape = EventsTrack {
            label: "bench.v",
            dimensions: &[],
            item_crate: sw_can_items::ITEMS_VERSION,
            item_path: SIGNAL_NUMBER_PATH,
            item_wire: sw_can_items::WIRE,
            spans: false,
        };
        let (track, _writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        let tracks = captures.lanes().expect("the lanes");

        let mut layout = LayoutOwned::new("session");
        assert!(Curves::default().follow((captures.store(), &tracks), &mut layout), "the layout changed");
        assert!(layout.numbers(track).graphs(), "a curve");

        let mut layout = LayoutOwned::new("session");
        layout.lane_mut(track).numbers = LaneNumbers::Items;
        assert!(!Curves::default().follow((captures.store(), &tracks), &mut layout), "what a person chose stands");
        assert!(!layout.numbers(track).graphs(), "the items");
    }
}

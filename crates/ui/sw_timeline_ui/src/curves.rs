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
    /// Has the lanes of plain numbers among `tracks` of `store` that are new draw as curves in `layout`; whether that changed it. A
    /// layout that says how every number draws stands, and so does what it says of a lane.
    pub(crate) fn follow(&mut self, (store, tracks): (&Store, &Tracks), layout: &mut LayoutOwned) -> bool {
        if self.version == Some(tracks.version()) || layout.numbers != LaneNumbers::Auto {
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

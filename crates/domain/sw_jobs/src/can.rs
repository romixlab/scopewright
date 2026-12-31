//! What a lane of CAN frames offers beside the analyses: the CAN panel on its track, where a DBC file names the signals
//! (CAN-6). A log read from a file has no device, so its lane is the way there.

use crate::offer::Offer;
use eventfull_core::ItemsOwned;
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::{Store, StoreError};

/// The id of the entry that opens the CAN panel on the lane's track.
pub const SIGNALS: &str = "can.signals";
/// What the entry says.
pub const LABEL: &str = "Signals of a DBC file\u{2026}";
/// The kind of the CAN panel in a layout.
pub const PANEL: &str = "can-bus";

/// What a click on it does.
const HOVER: &str = "Opens the CAN panel on this track: its frames by identifier, and the signals a DBC file names in them. Each \
                     signal ticked there gets a lane of its own";

/// Whether the items of `track` are received CAN frames.
///
/// # Errors
///
/// The store's.
pub fn is_frames(store: &Store, track: TrackRef) -> Result<bool, StoreError> {
    let described = store.described(track.run)?;
    let def = described.track_by_id(track.track);
    Ok(def.is_some_and(|def| match &def.items {
        ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. } => {
            item.krate.crate_id.as_str() == sw_can::FRAME_CRATE && item.path.as_str() == sw_can::FRAME_PATH
        }
        _ => false,
    }))
}

/// The entry of a lane of CAN frames.
pub(crate) fn entry() -> Offer {
    Offer {
        id: SIGNALS.to_owned(),
        label: LABEL.to_owned(),
        hover: HOVER.to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    }
}

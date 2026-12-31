//! What the lane of a camera offers beside the analyses: the Camera view on its track, which shows the frame at the playhead
//! (CAM-2).

use crate::offer::Offer;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Store;

/// The id of the entry that opens the Camera view on the lane's track.
pub const OPEN: &str = "camera.view";
/// What the entry says.
pub const LABEL: &str = "Camera view\u{2026}";
/// The kind of the Camera view in a layout.
pub const PANEL: &str = "camera";

/// What a click on it does.
const HOVER: &str = "Opens the Camera view on this track: the frame at the playhead, its number and time, and steps from frame to \
                     frame";

/// The camera of the lane `track`, in a run the store shows; `None` for a lane of anything else.
pub fn camera_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let runs = crate::analysis::runs_over(store, track).into_iter();
    runs.map(|run| TrackRef { run, track })
        .find(|camera| sw_camera::is_camera(store, *camera).unwrap_or(false))
}

/// The entry of the lane of a camera.
pub(crate) fn entry() -> Offer {
    Offer {
        id: OPEN.to_owned(),
        label: LABEL.to_owned(),
        hover: HOVER.to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offers::{self, Known};
    use sw_camera::fixtures::{Camera, store};

    #[test]
    fn the_lane_of_a_camera_offers_its_view() {
        let captures = store();
        let camera = Camera::of_frames(3).record(&captures, 1);
        assert_eq!(camera_of(captures.store(), camera.track), Some(camera));
        let offers = offers::of(&captures, camera.track, (&Known::default(), None));
        let entry = offers.iter().find(|offer| offer.id == OPEN).expect("offered");
        assert_eq!((entry.label.as_str(), entry.off.as_deref()), (LABEL, None));
    }
}

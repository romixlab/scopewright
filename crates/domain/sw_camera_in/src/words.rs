//! Why a camera cannot be used, in words for a person: what is so, and what to do.

use eventfull_camera_in::{Access, HolderOwned, ListedOwned, RefusalOwned};
use sw_camera_api::CAMERA_WHY_MAX;
use ww_api::prelude::MaxLen;

/// The system does not let this program open cameras.
#[cfg(target_os = "linux")]
const DENIED: &str = "This user may not open cameras. Add the user to the group \"video\", then sign in again.";
/// The system does not let this program open cameras.
#[cfg(not(target_os = "linux"))]
const DENIED: &str = "The system does not let Scopewright use cameras. Allow it in the privacy settings of the system.";
const NO_BANDWIDTH: &str =
    "The USB bus has no room for the frames of this camera. Plug one of the cameras into another port, or choose a smaller size.";
const GONE: &str = "This camera is not plugged in.";
/// Why a camera's recording ends alone at the setting `data.keep_free`.
pub const NO_ROOM: &str = "The camera stopped as the disk is nearly full (setting data.keep_free). The other sources go on.";

/// Why a camera is not opened while another project records it.
pub(crate) const RECORDED: &str = "This camera records already.";
/// Why a set-up does not change now.
pub(crate) const IS_OPEN: &str = "This camera is open. Close it, then change its set-up.";
/// Why a camera is not opened that others open or close at that moment.
pub(crate) const IS_MOVING: &str = "This camera is opening or closing right now. Try again.";

/// Who uses a camera of `holders`.
fn busy(holders: &[HolderOwned]) -> String {
    let names: Vec<&str> = holders.iter().map(|holder| holder.name.as_str()).filter(|name| !name.is_empty()).collect();
    match names.as_slice() {
        [] => "Another program uses this camera. Close it there first.".to_owned(),
        names => format!("{} uses this camera. Close it there first.", names.join(", ")),
    }
}

/// `refusal` for a person.
pub(crate) fn refused(refusal: &RefusalOwned) -> String {
    match refusal {
        RefusalOwned::NoSuchCamera { .. } | RefusalOwned::Gone => GONE.to_owned(),
        RefusalOwned::Busy { holders } => busy(holders),
        RefusalOwned::Denied => DENIED.to_owned(),
        RefusalOwned::NoBandwidth => NO_BANDWIDTH.to_owned(),
        other => format!("The camera does not open: {other}."),
    }
}

/// Why the camera `listed`, which this program has not open, cannot be opened; `None` where nothing speaks against it.
pub(crate) fn hindered(listed: &ListedOwned) -> Option<String> {
    if listed.access == Access::Denied {
        return Some(DENIED.to_owned());
    }
    (!listed.holders.is_empty()).then(|| busy(&listed.holders))
}

/// `why` as an answer holds it.
pub(crate) fn cut<const MAX: usize>(why: &str) -> MaxLen<String, MAX> {
    MaxLen::new(sw_actors::clipped(why, MAX)).expect("it was cut to fit")
}

const _: () = assert!(NO_BANDWIDTH.len() <= CAMERA_WHY_MAX, "the reasons fit an answer");

//! Where the Log panels of all windows find firmware files by themselves (LOG-1). The app gives it; a window that was
//! given nothing looks nowhere.

use std::sync::Arc;
use sw_across::Across;
use sw_log::released::Vendor;
#[cfg(not(target_arch = "wasm32"))]
use sw_log::search::Roots;

/// Where firmware files are found without the person.
#[derive(Clone, Default)]
pub struct Sources {
    /// The places on this PC and the cache; `None`: nothing is looked for and nothing is kept.
    #[cfg(not(target_arch = "wasm32"))]
    pub roots: Option<Roots>,
    /// What knows the released files; `None`: none can be fetched.
    pub vendor: Option<Arc<dyn Vendor>>,
    /// A released file is fetched without a click, as the person set it (`log.fetch_firmware_files`).
    pub fetches_by_itself: bool,
}

impl Sources {
    /// Whether there is a place to look at.
    pub(crate) fn has_any(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.roots.is_some() {
            return true;
        }
        self.vendor.is_some()
    }
}

/// From now on the windows of `across` look at `roots` and ask `vendor` for released files.
#[cfg(not(target_arch = "wasm32"))]
pub fn look_at(across: &Across, roots: Roots, vendor: Arc<dyn Vendor>) {
    across.change(|sources: &mut Sources| {
        sources.roots = Some(roots);
        sources.vendor = Some(vendor);
    });
}

/// From now on the windows of `across` look on this PC, at the places of WireWeaver's own tools, and ask `vendor` for
/// released files.
#[cfg(not(target_arch = "wasm32"))]
pub fn look_on_this_pc(across: &Across, vendor: Arc<dyn Vendor>) {
    look_at(across, Roots::this_pc(), vendor);
}

/// Says each frame whether a released file is fetched without a click.
pub fn fetch_by_itself(across: &Across, is_on: bool) {
    if across.with(|sources: &mut Sources| sources.fetches_by_itself != is_on) {
        across.change(|sources: &mut Sources| sources.fetches_by_itself = is_on);
    }
}

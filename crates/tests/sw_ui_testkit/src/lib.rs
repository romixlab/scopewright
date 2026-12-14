//! The headless UI harness: a window with the app's theme, fixed build info, image snapshots.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_fake_device as _;

use egui_kittest::SnapshotOptions;

/// The pixels of a snapshot that may differ: a PNG made on x86 differs from the aarch64 render by up to 2.
const SNAPSHOT_MAX_FAILED_PIXELS: usize = 4;

/// The options every image snapshot of the workspace is compared with.
#[must_use]
pub fn snapshot_options() -> SnapshotOptions {
    SnapshotOptions::new().max_failed_pixels(SNAPSHOT_MAX_FAILED_PIXELS)
}

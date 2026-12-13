//! What the hub port leaves in the app's own log (PLAT-15).

use crate::port::PortError;
use logweaver_marks::Text;

/// The port reached the hub.
pub(super) fn hub_found() {
    logweaver_marks::info!(name: "hub.found", "connected to the WireWeaver hub");
}

/// The connection to the hub ended.
pub(super) fn hub_lost() {
    logweaver_marks::info!(name: "hub.lost", "the WireWeaver hub went away");
}

/// The hub's devices could not be read because of `error`.
pub(super) fn list_failed(error: &PortError) {
    logweaver_marks::warn!(
        name: "hub.error",
        "the devices could not be read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An opened device did not tell its firmware because of `error`.
pub(super) fn no_firmware(error: &dyn core::fmt::Display) {
    logweaver_marks::info!(
        name: "device.no_firmware",
        "a device did not tell its firmware: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

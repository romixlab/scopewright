//! What the hub port leaves in the app's own log (PLAT-15).

use logweaver_marks::Text;

/// A `warn` mark named `$name`, of `$message` with `error` as its only field.
macro_rules! warn_error {
    ($name:literal, $message:literal, $error:expr) => {
        logweaver_marks::warn!(
            name: $name,
            $message,
            error: str = Text::format(format_args!("{}", $error)).as_str()
        )
    };
}

/// The WireWeaver hub runs, and its devices are listed.
pub(super) fn hub_found() {
    logweaver_marks::info!(name: "hub.found", "the WireWeaver hub runs");
}

/// The WireWeaver hub stopped; the devices of this PC are still listed.
pub(super) fn hub_lost() {
    logweaver_marks::info!(name: "hub.lost", "the WireWeaver hub went away");
}

/// The servers on the LAN are not listed because of `error`.
pub(super) fn no_lan(error: &dyn core::fmt::Display) {
    warn_error!("hub.no_lan", "the LAN is not searched for devices: {error}", error);
}

/// The search of the LAN started.
pub(super) fn lan_started() {
    logweaver_marks::info!(name: "hub.lan", "the LAN is searched for devices");
}

/// The devices could not be read because of `error`.
pub(super) fn list_failed(error: &dyn core::fmt::Display) {
    warn_error!("hub.error", "the devices could not be read: {error}", error);
}

/// An opened device did not tell its firmware because of `error`.
pub(super) fn no_firmware(error: &dyn core::fmt::Display) {
    logweaver_marks::info!(
        name: "device.no_firmware",
        "a device did not tell its firmware: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

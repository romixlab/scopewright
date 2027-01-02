//! What the demo leaves in the app's own log (PLAT-15).

use logweaver_marks::Text;
use sw_session_host::mounts::MountError;

/// The demo's device is not taken off its role because of `error`.
pub(crate) fn not_mounted(error: &MountError) {
    logweaver_marks::warn!(
        name: "device.not_mounted",
        "an open device has no mount: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// `what` of the demo went wrong (PLAT-60, PLAT-10), because of `error`: "a scene was not written".
pub(crate) fn demo_failed(what: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "demo.failed",
        "the demo: {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

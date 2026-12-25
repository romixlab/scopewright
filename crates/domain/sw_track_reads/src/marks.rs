//! What the reads leave in the app's own log (PLAT-15): what could not be read, and why.

use logweaver_marks::Text;

/// A track could not be read because of `error`.
pub fn not_read(error: &sw_capture::eventfull_store::StoreError) {
    logweaver_marks::warn!(
        name: "capture.not_read",
        "a track could not be read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The API of a device in a run does not hold together because of `error`: its items are told as bytes.
pub(crate) fn api_not_read(error: &sw_devices::StreamsError) {
    logweaver_marks::warn!(
        name: "capture.api_not_read",
        "the API of a recorded device does not hold together: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The API a run carries does not decode because of `error`: the items it describes are told as bytes.
pub(crate) fn bundle_not_read(error: &wire_weaver::shrink_wrap::Error) {
    logweaver_marks::warn!(
        name: "capture.bundle_not_read",
        "an API a run carries does not decode: {error}",
        error: str = Text::format(format_args!("{error:?}")).as_str()
    );
}

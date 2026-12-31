//! What the devices and their recordings leave in the app's own log (PLAT-15).

use logweaver_marks::Text;
use sw_actors::head;
use sw_devices::StreamsError;
use sw_session::TapeError;
use ww_si::Count;
use ww_si::units::Item;

/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments with the other fields.
const PATH_HEAD_MAX: usize = 96;

/// What is remembered of a device holds until the app closes and no longer (REC-22), because of `error`.
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
pub(crate) fn device_not_kept(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "sources.not_kept",
        "a device's settings hold until the app closes, not kept: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// What is remembered of the devices was not read from its file (REC-22), because of `error`: they take the defaults.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn devices_not_read(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "sources.not_read",
        "how the sources are recorded was not read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The streams of the device under `role` are not listed because of `error`.
pub(crate) fn no_streams(role: &str, error: &StreamsError) {
    logweaver_marks::warn!(
        name: "device.no_streams",
        "the streams of {role} are not listed: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The stream `stream` of the device under `role` is left out of a recording of every source because of `error`.
pub(crate) fn not_opened(role: &str, stream: &str, error: &wire_weaver::call::Error) {
    logweaver_marks::warn!(
        name: "record.not_opened",
        "{role} {stream} is not recorded: {error}",
        role: str = role,
        stream: str = head(stream, PATH_HEAD_MAX),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A recording did not start because of `error`; its causes follow it.
pub(crate) fn not_recorded(error: &TapeError) {
    let cause = core::error::Error::source(error).map_or_else(String::new, ToString::to_string);
    logweaver_marks::warn!(
        name: "record.not_started",
        "the recording did not start: {error}: {cause}",
        error: str = Text::format(format_args!("{error}")).as_str(),
        cause: str = Text::format(format_args!("{cause}")).as_str()
    );
}

/// `count` observable properties of the device under `role` are not among its sources: there are too many.
pub(crate) fn properties_left_out(role: &str, count: Count<Item, u64>) {
    logweaver_marks::warn!(
        name: "device.properties_left_out",
        "{count} observable properties of {role} are not listed, it has too many",
        count: u64 = count.get(),
        role: str = role
    );
}

/// The take of the sound card's input under `role` failed because of `error`: its tape gets what came before (DEV-19).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sound_ended_early(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.sound_ended_early",
        "the take of {role} ended early, what came before is kept: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The take of the sound card's input under `role` placed no run on a tape (DEV-19), because of `error`.
#[cfg(not(target_arch = "wasm32"))]
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
pub(crate) fn sound_not_placed(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.sound_not_placed",
        "the take of {role} is on no tape: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The slot `name` of a device is not served, because of `error`.
pub(crate) fn slot_not_followed(name: &str, error: &sw_devices::PortError) {
    logweaver_marks::warn!(
        name: "devices.slot_not_followed",
        "the slot {slot} of a device is not served: {error}",
        slot: str = name,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The session does not tell when its sources change, because of `error`.
pub(crate) fn sources_not_followed(error: &std::io::Error) {
    logweaver_marks::warn!(
        name: "sources.not_followed",
        "a change of the sources is not told: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The take of `card` is on other tracks than the one before, because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn tracks_apart(card: &str, error: &eventfull_audio_record::RecordError) {
    logweaver_marks::warn!(
        name: "record.tracks_apart",
        "{card} does not go on with its tracks: {error}",
        card: str = head(card, PATH_HEAD_MAX),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A run on no tape does not read, so it is not listed among the recordings on no tape (REC-24), because of `error`.
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
pub(crate) fn stray_not_read(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.stray_not_read",
        "a run on no tape does not read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

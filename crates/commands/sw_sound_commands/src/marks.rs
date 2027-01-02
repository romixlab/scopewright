//! What the commands on sound files leave in the app's own log (PLAT-15).

use logweaver_marks::Text;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use sw_session_host::logged::path_refused;

/// A sound file did not open as a tape (FILE-2): `what` says which step failed, `error` why.
pub(crate) fn sound_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "sound.failed",
        "{what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A sound file was read, but not all of it: what is `missing`.
pub(crate) fn sound_incomplete(missing: &str) {
    logweaver_marks::warn!(
        name: "sound.incomplete",
        "a sound file was read, but {missing}",
        missing: str = missing
    );
}

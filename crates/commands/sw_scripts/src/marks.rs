//! What the ends of scripts leave in the app's own log (PLAT-15).

use sw_actors::head;

/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments.
const PATH_HEAD_MAX: usize = 96;

/// A script of a project that closes, or of the app as it quits, did not end within its time.
pub(super) fn scripts_late() {
    logweaver_marks::warn!(name: "script.late", "a script did not end in time, its project goes without it");
}

/// The project of a script closed, and what it switched on at `path` stays on.
pub(super) fn stays_on(path: &str) {
    logweaver_marks::warn!(name: "script.stays_on", "a script left it on: {path}", path: str = head(path, PATH_HEAD_MAX));
}

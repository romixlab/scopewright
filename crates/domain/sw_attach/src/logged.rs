//! What the decoders leave in the app's own log.

use sw_session_host::calls::cut;
pub(crate) use sw_session_host::logged::project_failed;

/// Most bytes a mark tells of why no process of their own runs the decoders.
const WHY_MAX: usize = 96;

/// Decoders run in the app, since `why` keeps them from a process of their own (DEC-1).
pub(crate) fn decodes_in_app(why: &str) {
    logweaver_marks::warn!(
        name: "decoder.in_app",
        "decoders run in the app, where a hanging one cannot be stopped: {why}",
        why: str = cut(why, WHY_MAX)
    );
}

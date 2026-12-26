//! What the decoders leave in the app's own log.

use logweaver_marks::Text;
use sw_session_host::calls::cut;

/// Most bytes a mark tells of why no process of their own runs the decoders.
const WHY_MAX: usize = 96;

/// A run of the project could not be `what`, because of `error`.
pub(crate) fn project_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "project.failed",
        "a project file could not be {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// Decoders run in the app, since `why` keeps them from a process of their own (DEC-1).
pub(crate) fn decodes_in_app(why: &str) {
    logweaver_marks::warn!(
        name: "decoder.in_app",
        "decoders run in the app, where a hanging one cannot be stopped: {why}",
        why: str = cut(why, WHY_MAX)
    );
}

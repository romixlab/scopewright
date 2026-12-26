//! What several parts of a session leave in the app's own log.

use logweaver_marks::Text;

/// A file of the project could not be `what`, because of `error`.
pub fn project_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "project.failed",
        "a project file could not be {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

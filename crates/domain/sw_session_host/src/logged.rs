//! What several parts of a session leave in the app's own log.

use logweaver_marks::Text;
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::PathRefused;

/// A file of the project could not be `what`, because of `error`.
pub fn project_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "project.failed",
        "a project file could not be {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An agent's or a tool's path of a project or a sound file was refused, because of `refused`.
#[cfg(not(target_arch = "wasm32"))]
pub fn path_refused(refused: &PathRefused) {
    logweaver_marks::info!(
        name: "project.path_refused",
        "a file path was refused: {refused}",
        refused: str = Text::format(format_args!("{refused}")).as_str()
    );
}

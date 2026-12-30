//! What the area leaves in the app's own log (PLAT-15).

#[cfg(not(target_arch = "wasm32"))]
use logweaver_marks::Text;

/// A file to take into a project's data did not open, because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn import_failed(error: &std::io::Error) {
    logweaver_marks::warn!(
        name: "import.failed",
        "a file to import did not open: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

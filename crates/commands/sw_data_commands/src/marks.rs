//! What the area leaves in the app's own log (PLAT-15).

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

/// An importer that a call named took no recording from its file, because of `why`.
pub(crate) fn not_read(why: &str) {
    logweaver_marks::warn!(
        name: "import.not_read",
        "an importer did not take a file in: {why}",
        why: str = Text::format(format_args!("{why}")).as_str()
    );
}

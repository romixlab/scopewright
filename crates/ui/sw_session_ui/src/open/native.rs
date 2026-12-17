//! The system's file dialog.

use super::Picker;
use std::path::PathBuf;
use wire_weaver::call::BoxFuture;

/// The system's file dialog: the sound files are listed first.
pub struct Dialog;

impl Picker for Dialog {
    fn pick(&self) -> BoxFuture<'static, Option<PathBuf>> {
        Box::pin(async {
            let picked = rfd::AsyncFileDialog::new()
                .set_title("Open a sound file or a project")
                .add_filter("Sound files", &["wav", "flac"])
                .add_filter("Projects", &["wwt"])
                .pick_file()
                .await;
            picked.map(|handle| handle.path().to_path_buf())
        })
    }
}

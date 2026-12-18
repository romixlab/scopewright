//! The system's file dialog.

use super::{PickKind, Picker};
use std::path::PathBuf;
use wire_weaver::call::BoxFuture;

/// The system's file dialog.
pub struct Dialog;

impl Picker for Dialog {
    fn pick(&self, kind: PickKind) -> BoxFuture<'static, Option<PathBuf>> {
        let (title, label, extensions) = spec(kind);
        Box::pin(async move {
            let picked = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, extensions).pick_file().await;
            picked.map(|handle| handle.path().to_path_buf())
        })
    }
}

/// The dialog's title and its one filter's label and extensions, for `kind`.
fn spec(kind: PickKind) -> (&'static str, &'static str, &'static [&'static str]) {
    match kind {
        PickKind::Project => ("Open a project", "Projects", &["wwt"]),
        PickKind::Audio => ("Import an audio file", "Sound files", &["wav", "flac"]),
    }
}

#[cfg(test)]
mod tests {
    use super::{PickKind, spec};

    #[test]
    fn open_asks_for_a_project_import_audio_asks_for_sound_files() {
        assert_eq!(spec(PickKind::Project).2, &["wwt"]);
        assert_eq!(spec(PickKind::Audio).2, &["wav", "flac"]);
    }
}

//! The system's file dialog.

use super::model::SOUNDS;
use super::{PickKind, Picker};
use std::path::{Path, PathBuf};
use wire_weaver::call::BoxFuture;

/// The system's file dialog.
pub struct Dialog;

impl Picker for Dialog {
    fn pick(&self, kind: PickKind, from: Option<PathBuf>) -> BoxFuture<'static, Vec<PathBuf>> {
        let (title, label, extensions) = spec(kind);
        Box::pin(async move {
            let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, extensions);
            let dialog = if kind == PickKind::Data {
                // an instrument may end its files in anything
                dialog.add_filter("All files", &["*"])
            } else {
                dialog
            };
            let dialog = match from {
                Some(folder) => dialog.set_directory(folder),
                None => dialog,
            };
            let picked = match kind {
                PickKind::Project | PickKind::Data | PickKind::File => dialog.pick_file().await.into_iter().collect(),
                PickKind::Audio => dialog.pick_files().await.unwrap_or_default(),
            };
            picked.iter().map(|handle| handle.path().to_path_buf()).collect()
        })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        save(suggested, "Save the project as", ("Projects", "wwt"))
    }

    fn save_report(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        save(suggested, "Save the report as", ("Reports", "zip"))
    }
}

/// The file the person picks in a dialog headed `title`, which opens on `suggested` and shows the files of `label`.
fn save(
    suggested: PathBuf,
    title: &'static str,
    (label, extension): (&'static str, &'static str),
) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
    let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, &[extension]);
    Box::pin(async move { Ok(picked(dialog, &suggested).await) })
}

/// The file the person picks in `dialog`, which opens on `suggested`.
async fn picked(mut dialog: rfd::AsyncFileDialog, suggested: &Path) -> Option<PathBuf> {
    if let Some(folder) = suggested.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        dialog = dialog.set_directory(folder);
    }
    if let Some(name) = suggested.file_name().and_then(|name| name.to_str()) {
        dialog = dialog.set_file_name(name);
    }
    dialog.save_file().await.map(|handle| handle.path().to_path_buf())
}

/// The dialog's title and its one filter's label and extensions, for `kind`.
fn spec(kind: PickKind) -> (&'static str, &'static str, &'static [&'static str]) {
    match kind {
        PickKind::Project => ("Open a project or a bug report", "Projects and reports", &["wwt", "zip"]),
        PickKind::Audio => ("Import an audio file", "Sound files", &SOUNDS),
        PickKind::Data => ("Import a data file", "Tables", &["csv", "tsv", "tab", "txt", "dat", "asc", "ngs"]),
        PickKind::File => ("Keep a file in the project", "All files", &["*"]),
    }
}

#[cfg(test)]
mod tests {
    use super::{PickKind, SOUNDS, spec};

    #[test]
    fn open_asks_for_a_project_or_a_report_import_audio_asks_for_sound_files() {
        assert_eq!(spec(PickKind::Project).2, &["wwt", "zip"]);
        assert_eq!(spec(PickKind::Audio).2, &SOUNDS);
        assert!(SOUNDS.contains(&"wav") && SOUNDS.contains(&"mp3"));
    }
}

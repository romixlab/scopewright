//! The system's file dialog.

use super::{Ask, PickKind, Picker};
use std::path::{Path, PathBuf};
use sw_panels::dialog;
use wire_weaver::call::BoxFuture;

/// The system's file dialog.
pub struct Dialog;

impl Picker for Dialog {
    fn pick(&self, ask: Ask, from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async move {
            let Ask { kind, title, filters } = ask;
            let dialog = rfd::AsyncFileDialog::new().set_title(title);
            let dialog = filters.iter().fold(dialog, |dialog, filter| dialog.add_filter(&filter.label, &filter.endings));
            let picked = dialog::ask(from, |folder| async move {
                let dialog = match folder {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                };
                let picked = match kind {
                    PickKind::Project | PickKind::File | PickKind::Importer | PickKind::Model => vec![dialog.pick_file().await?],
                    PickKind::Audio | PickKind::Data | PickKind::Packets | PickKind::Any => dialog.pick_files().await?,
                };
                Some(picked.iter().map(|handle| handle.path().to_path_buf()).collect())
            });
            Ok(picked.await?.unwrap_or_default())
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
    Box::pin(async move { picked(dialog, &suggested).await })
}

/// The file the person picks in `dialog`, which opens on `suggested`.
async fn picked(mut dialog: rfd::AsyncFileDialog, suggested: &Path) -> Result<Option<PathBuf>, String> {
    if let Some(name) = suggested.file_name().and_then(|name| name.to_str()) {
        dialog = dialog.set_file_name(name);
    }
    let folder = suggested.parent().map(Path::to_path_buf);
    let picked = dialog::ask(folder, |folder| async move {
        let dialog = match folder {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        };
        dialog.save_file().await.map(|handle| handle.path().to_path_buf())
    });
    picked.await
}

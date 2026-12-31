//! The system's file dialog.

use super::model::{PACKETS, SOUNDS};
use super::{PickKind, Picker};
use std::path::{Path, PathBuf};
use sw_panels::dialog;
use wire_weaver::call::BoxFuture;

/// The system's file dialog.
pub struct Dialog;

impl Picker for Dialog {
    fn pick(&self, kind: PickKind, from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async move {
            let (title, filters) = spec(kind);
            let dialog = rfd::AsyncFileDialog::new().set_title(title);
            let dialog = filters.iter().fold(dialog, |dialog, (label, endings)| dialog.add_filter(*label, endings));
            let picked = dialog::ask(from, |folder| async move {
                let dialog = match folder {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                };
                let picked = match kind {
                    PickKind::Project | PickKind::File => vec![dialog.pick_file().await?],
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

/// The endings of the CAN logs a session opens (CAN-8). An `.asc` may be a table too: its first lines tell them apart.
const CAN_LOGS: [&str; 2] = ["log", "asc"];
/// The endings of files with tables that the app's own readers know.
const TABLES: [&str; 7] = ["csv", "tsv", "tab", "txt", "dat", "asc", "ngs"];
/// The ending of the files that name the signals of CAN frames (CAN-6).
const DBC: [&str; 1] = ["dbc"];
/// The filter that hides nothing: an instrument may end its files in anything.
const ALL: (&str, &[&str]) = ("All files", &["*"]);

/// A filter's label and the endings it shows.
type Filter = (&'static str, Vec<&'static str>);

/// The dialog's title for `kind`, and its filters, the one it opens with first.
fn spec(kind: PickKind) -> (&'static str, Vec<Filter>) {
    let sounds = || ("Sound files", SOUNDS.to_vec());
    let tables = || ("Tables", TABLES.to_vec());
    let packets = || ("Network captures", PACKETS.to_vec());
    let can = || ("CAN logs", CAN_LOGS.to_vec());
    let signals = || ("DBC files", DBC.to_vec());
    let all = || (ALL.0, ALL.1.to_vec());
    let logs_and_signals = || ("CAN logs and DBC files", [&PACKETS[..], &CAN_LOGS[..], &DBC[..]].concat());
    match kind {
        PickKind::Project => ("Open a project or a bug report", vec![("Projects and reports", vec!["wwt", "zip"])]),
        PickKind::Audio => ("Import an audio file", vec![sounds()]),
        PickKind::Packets => ("Import a capture", vec![packets(), can(), logs_and_signals(), signals(), all()]),
        PickKind::Data => ("Import data files", vec![tables(), all()]),
        PickKind::File => ("Keep a file in the project", vec![all()]),
        PickKind::Any => {
            let every = (
                "Sound files, tables and captures",
                [&SOUNDS[..], &TABLES[..], &PACKETS[..], &["log"], &DBC[..]].concat(),
            );
            ("Import files", vec![every, sounds(), tables(), packets(), can(), signals(), all()])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PickKind, SOUNDS, spec};

    #[test]
    fn open_asks_for_a_project_or_a_report_import_audio_asks_for_sound_files() {
        assert_eq!(spec(PickKind::Project).1, [("Projects and reports", vec!["wwt", "zip"])]);
        assert_eq!(spec(PickKind::Audio).1, [("Sound files", SOUNDS.to_vec())]);
        assert!(SOUNDS.contains(&"wav") && SOUNDS.contains(&"mp3"));
    }

    #[test]
    fn import_a_file_shows_every_kind_first_and_can_show_all() {
        let filters = spec(PickKind::Any).1;
        let labels: Vec<_> = filters.iter().map(|(label, _)| *label).collect();
        assert_eq!(
            labels,
            [
                "Sound files, tables and captures",
                "Sound files",
                "Tables",
                "Network captures",
                "CAN logs",
                "DBC files",
                "All files"
            ]
        );
        assert!(["wav", "csv", "ngs", "pcapng", "dbc"].iter().all(|ending| filters[0].1.contains(ending)));
    }
}

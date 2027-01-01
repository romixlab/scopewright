//! Where an export goes: the system's dialog that asks, a file name made of the export's title, and the folder of
//! the last export and the format last chosen for each sort of track, kept in egui's memory for the next one (FILE-8).

use crate::model::taken;
use egui::{Context, Id};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_panels::Failed;
use ve_basics::calls::im_promise::Promise;
use wire_weaver::call::BoxFuture;

/// Longest file name made of a title, in characters.
const NAME_MAX: usize = 100;
/// The name of an export whose title leaves none.
const NAMELESS: &str = "export";

/// Asks where a file goes; a test answers in the place of the system's dialog.
pub trait SavePicker: Send + Sync {
    /// The path the person gave a file first called `suggested`, of the format `label` with files ending in
    /// `extension`; `None` when they gave none. The dialog itself asks before it answers a file already there.
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn save(&self, suggested: PathBuf, label: String, extension: String) -> BoxFuture<'static, Result<Option<PathBuf>, String>>;
}

/// The picker of a window, kept in egui's memory.
#[derive(Clone)]
struct Held(Arc<dyn SavePicker>);

/// Makes the export windows `ctx` draws ask `picker` instead of the system's dialog.
pub fn set_picker(ctx: &Context, picker: Arc<dyn SavePicker>) {
    ctx.data_mut(|data| data.insert_temp(Id::unique("sw_export_ui.picker"), Held(picker)));
}

/// What the export windows `ctx` draws ask, and other parts of the app that write a file; `None` on the web, which has no paths.
#[cfg_attr(target_arch = "wasm32", expect(clippy::unnecessary_wraps, reason = "the web has no dialog"))]
pub fn picker(ctx: &Context) -> Option<Arc<dyn SavePicker>> {
    let held = ctx.data(|data| data.get_temp::<Held>(Id::unique("sw_export_ui.picker"))).map(|held| held.0);
    #[cfg(not(target_arch = "wasm32"))]
    let held = held.or_else(|| Some(Arc::new(System)));
    held
}

/// The system's dialog.
#[cfg(not(target_arch = "wasm32"))]
struct System;

#[cfg(not(target_arch = "wasm32"))]
impl SavePicker for System {
    fn save(&self, suggested: PathBuf, label: String, extension: String) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        Box::pin(async move {
            let mut dialog = rfd::AsyncFileDialog::new().set_title("Export as").add_filter(label, &[extension]);
            if let Some(name) = suggested.file_name().and_then(|name| name.to_str()) {
                dialog = dialog.set_file_name(name);
            }
            let folder = suggested.parent().map(Path::to_path_buf);
            let picked = sw_panels::dialog::ask(folder, |folder| async move {
                let dialog = match folder {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                };
                dialog.save_file().await.map(|handle| handle.path().to_path_buf())
            });
            picked.await
        })
    }
}

/// What the person picked in the system's dialog.
pub(crate) struct Picked {
    path: String,
    /// Whether a file was there then: the dialog asked about that one. A file that comes later was shown to nobody.
    was_there: bool,
}

impl Picked {
    /// Whether the person agreed in the dialog to write over the file at `path`.
    pub(crate) fn replaces(&self, path: &str) -> bool {
        self.was_there && self.path == path
    }

    /// The folder of the file.
    pub(crate) fn folder(&self) -> Option<&str> {
        Path::new(&self.path).parent()?.to_str()
    }
}

/// What the dialog `asked` answers, and whether a file is there as it does.
pub(crate) async fn pick(asked: BoxFuture<'static, Result<Option<PathBuf>, String>>) -> Result<Option<Picked>, Failed> {
    let picked = asked.await.map_err(Failed::new)?;
    Ok(picked.map(|path| Picked {
        path: path.to_string_lossy().into_owned(),
        // one that cannot be looked up counts as new: the export then asks
        was_there: path.exists(),
    }))
}

/// Puts what the dialog `browsing` answered into `path` and `picked`; or says in `failed` why none opened.
pub(crate) fn browsed(
    browsing: &mut Option<Promise<Option<Picked>, Failed>>,
    (path, picked, failed): (&mut String, &mut Option<Picked>, &mut Option<String>),
) {
    match taken(browsing) {
        Some(Ok(Some(answer))) => {
            path.clone_from(&answer.path);
            *picked = Some(answer);
        }
        Some(Err(why)) => *failed = Some(why.to_string()),
        Some(Ok(None)) | None => {}
    }
}

/// A file name made of `title`, without an extension: what no file system takes in a name becomes a dash.
pub fn file_name(title: &str) -> String {
    let safe = |c: char| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c };
    let name: String = title.chars().map(safe).take(NAME_MAX).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() { NAMELESS.to_owned() } else { name.to_owned() }
}

/// What a person chose last.
#[derive(Clone, Copy)]
pub(crate) enum Last {
    /// The folder of its file.
    Folder,
    /// The id of the format last chosen for this sort of track.
    Format(&'static str),
}

impl Last {
    fn id(self) -> Id {
        match self {
            Self::Folder => Id::unique("sw_export_ui.folder"),
            Self::Format(sort) => Id::unique(("sw_export_ui.format", sort)),
        }
    }

    /// What it was; `None` before the first.
    pub(crate) fn read(self, ctx: &Context) -> Option<String> {
        ctx.data_mut(|data| data.get_persisted(self.id()))
    }

    /// Keeps `value` for the next export.
    pub(crate) fn keep(self, ctx: &Context, value: String) {
        ctx.data_mut(|data| data.insert_persisted(self.id(), value));
    }
}

/// `path` with the extension `to` in place of `from`; as it is where it ends in another.
pub(crate) fn with_extension(path: &str, (from, to): (&str, &str)) -> String {
    let path = Path::new(path);
    let ends = path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case(from));
    let path = if ends { path.with_extension(to) } else { path.to_path_buf() };
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::{NAME_MAX, file_name, with_extension};

    #[test]
    fn a_title_becomes_a_name_every_file_system_takes() {
        assert_eq!(file_name("Spectrum of Hall"), "Spectrum of Hall");
        assert_eq!(file_name("A/B: \"x\"?"), "A-B- -x--");
        assert_eq!(file_name(" .. "), "export");
        assert_eq!(file_name(&"ü".repeat(300)).chars().count(), NAME_MAX);
    }

    #[test]
    fn another_format_changes_its_own_extension_only() {
        assert_eq!(with_extension("a/b.csv", ("csv", "xlsx")), "a/b.xlsx");
        assert_eq!(with_extension("a/b.v2", ("csv", "xlsx")), "a/b.v2");
    }
}

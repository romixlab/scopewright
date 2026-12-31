//! The DBC files of the project, the one that names the signals, and a file of this computer brought in among them.

use crate::request;
use egui::{Context, Id};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use sw_across::Across;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPlaceOwned, TrackRef, WallTime};
use sw_api::sw_data_api::{Data as _, EntryQueryOwned, EntrySort, KindFilter};
use sw_dbc::{Database, FILE_MAX};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The folder of a project that takes a file brought in.
const FOLDER: &str = "files/can";
/// What a DBC file ends in.
const EXTENSION: &str = "dbc";
/// Most entries of the project looked through for DBC files.
const ENTRIES_MAX: usize = 1_000;

/// The file the person picks; `None` when they closed the dialog without one. An error is why the dialog did not open.
pub type Picked = Pin<Box<dyn Future<Output = Result<Option<PathBuf>, String>> + Send>>;

/// What asks the person for a DBC file.
pub trait Picker: Send + Sync {
    /// Asks for the file.
    fn pick(&self) -> Picked;
}

/// The system's file dialog.
#[cfg(not(target_arch = "wasm32"))]
struct Dialog;

#[cfg(not(target_arch = "wasm32"))]
impl Picker for Dialog {
    fn pick(&self) -> Picked {
        Box::pin(async {
            let dialog = rfd::AsyncFileDialog::new().set_title("Bring in a DBC file");
            let dialog = dialog.add_filter("DBC files", &["dbc", "DBC"]);
            let picked = |_folder| async move { dialog.pick_file().await.map(|picked| picked.path().to_path_buf()) };
            sw_panels::dialog::ask(None, picked).await
        })
    }
}

/// Where a window keeps the picker it was given.
fn key() -> Id {
    Id::unique("sw_can_ui picker")
}

/// From now on `picker` asks for a DBC file in the windows of `ctx`, in place of the system's dialog.
pub fn use_picker(ctx: &Context, picker: Arc<dyn Picker>) {
    ctx.data_mut(|data| data.insert_temp(key(), picker));
}

/// What asks for the file in the windows of `ctx`; `None` on the web, where a page gets no path.
pub(super) fn picker(ctx: &Context) -> Option<Arc<dyn Picker>> {
    ctx.data(|data| data.get_temp(key())).or_else(system)
}

#[cfg(not(target_arch = "wasm32"))]
fn system() -> Option<Arc<dyn Picker>> {
    Some(Arc::new(Dialog))
}

#[cfg(target_arch = "wasm32")]
fn system() -> Option<Arc<dyn Picker>> {
    None
}

/// The DBC files of the project, and what the one says that names the bus's signals.
#[derive(Clone, Default)]
pub(crate) struct Naming {
    /// Their paths with when each was changed last, or why they were not listed.
    pub(super) files: Vec<(String, WallTime)>,
    pub(super) unlisted: Option<String>,
    pub(super) chosen: Option<Chosen>,
}

/// The file that names the signals, as it was at a time.
#[derive(Clone)]
pub(super) struct Chosen {
    pub(super) path: String,
    /// `None` when it does not lie in the project.
    changed: Option<WallTime>,
    pub(super) says: Result<Arc<Database>, String>,
}

impl Naming {
    /// Whether the signals have the names they have in `other`.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        let of = |naming: &Self| naming.chosen.as_ref().map(|chosen| (chosen.path.clone(), chosen.changed));
        of(self) == of(other)
    }

    /// The messages of the chosen file.
    pub(crate) fn database(&self) -> Option<&Arc<Database>> {
        self.chosen.as_ref()?.says.as_ref().ok()
    }
}

/// Lists the DBC files of the project and reads the one at the path `dbc`, unless `last` holds it as it still is.
pub(crate) async fn naming(api: &Caller, dbc: Option<String>, last: &Naming) -> Naming {
    let (files, unlisted) = match listed(api).await {
        Ok(files) => (files, None),
        Err(why) => (Vec::new(), Some(why)),
    };
    let Some(path) = dbc else {
        return Naming { files, unlisted, chosen: None };
    };
    let changed = files.iter().find(|(file, _)| *file == path).map(|(_, changed)| *changed);
    let known = last
        .chosen
        .as_ref()
        .filter(|chosen| chosen.path == path && changed.is_some() && chosen.changed == changed && chosen.says.is_ok());
    let chosen = match known {
        Some(known) => known.clone(),
        None => Chosen { says: says(api, &path).await, path, changed },
    };
    Naming { files, unlisted, chosen: Some(chosen) }
}

/// The DBC files of the project by their paths, with when each was changed last.
async fn listed(api: &Caller) -> Result<Vec<(String, WallTime)>, String> {
    let ending = format!(".{EXTENSION}");
    let text = MaxLen::new(ending).map_err(|error| error.to_string())?;
    let (mut found, mut seen, mut after) = (Vec::new(), 0_usize, None);
    loop {
        let query = EntryQueryOwned {
            place: DataPlaceOwned::Project,
            under: None,
            kind: Some(KindFilter::Files),
            text: Some(text.clone()),
            sort: EntrySort::Path,
        };
        let page = api.data().list(&api.cx(), query, after).await.map_err(|error| error.to_string())?;
        let entries = page.entries.into_inner();
        seen += entries.len();
        let files = entries.into_iter().map(|entry| (entry.path.0.into_inner(), entry.changed));
        found.extend(files.filter(|(path, _)| is_dbc(Path::new(path))));
        after = page.next;
        if after.is_none() || seen >= ENTRIES_MAX {
            return Ok(found);
        }
    }
}

/// Whether `path` is a DBC file by its name.
pub fn is_dbc(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

/// What the DBC file at `path` of the project says.
async fn says(api: &Caller, path: &str) -> Result<Arc<Database>, String> {
    let bytes = request::read_file(api, path, Bytes::new(FILE_MAX as u64)).await?;
    let bytes = bytes.ok_or_else(|| format!("{path} is not in the project any more"))?;
    Ok(Arc::new(sw_dbc::parse(&bytes)))
}

/// What came of bringing in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Brought {
    /// The person closed the dialog.
    Nothing,
    /// It lies at this path of the project.
    At(String),
    /// Another file lies where it would: the file on the disk, and the path in the project.
    Taken(PathBuf, String),
}

/// Copies the DBC file `from` of this computer into the project. Where another file has its name, it does so only to `replace`
/// it.
///
/// # Errors
///
/// Why it was not brought in, in words.
pub async fn bring(api: Caller, from: PathBuf, replace: bool) -> Result<Brought, String> {
    let file = from
        .file_name()
        .and_then(|file| file.to_str())
        .ok_or("the name of this file is no text: rename it")?;
    if !is_dbc(&from) {
        return Err(format!("{file} is no DBC file: its name does not end in .{EXTENSION}"));
    }
    let to = format!("{FOLDER}/{file}");
    let bytes = on_disk(&from).map_err(|error| format!("{}: {error}", from.display()))?;
    if bytes.len() > FILE_MAX {
        return Err(format!("{file} is longer than {}", Bytes::new(FILE_MAX as u64)));
    }
    let there = match request::read_file(&api, &to, Bytes::new(FILE_MAX as u64)).await {
        Ok(there) => there,
        // what cannot be read there can be replaced
        Err(_) if replace => None,
        Err(why) => return Err(why),
    };
    match there {
        Some(there) if there == bytes => return Ok(Brought::At(to)),
        Some(_) if !replace => return Ok(Brought::Taken(from, to)),
        _ => {}
    }
    request::put_file(&api, &to, &bytes, replace).await?;
    Ok(Brought::At(to))
}

/// The bytes of the file `from` of this computer, one more than a DBC file has at most.
fn on_disk(from: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(from)?;
    file.take(FILE_MAX as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Most files that wait for the panel that brings them in; the oldest goes first.
const WISHES_MAX: usize = 16;

/// The files that wait for the panel of a track to bring them in.
#[derive(Default)]
struct Wishes(Vec<(TrackRef, PathBuf)>);

/// Has the CAN panel of `track` bring the DBC file `file` of this computer into the project and name the signals by it: the
/// panel that is open on the track in any window that shares with `ctx`, else the one opened next. The panel says what came
/// of it, and asks when another file has the name.
pub fn bring_into(ctx: &Context, track: TrackRef, file: PathBuf) {
    Across::of(ctx).change(|Wishes(waiting)| {
        if waiting.len() >= WISHES_MAX {
            waiting.remove(0);
        }
        waiting.push((track, file));
    });
}

/// The file that waits for the panel of `track`, once.
pub(crate) fn wished(ctx: &Context, track: TrackRef) -> Option<PathBuf> {
    Across::of(ctx).show(ctx, |Wishes(waiting)| {
        let at = waiting.iter().position(|(of, _)| *of == track)?;
        Some(waiting.remove(at).1)
    })
}

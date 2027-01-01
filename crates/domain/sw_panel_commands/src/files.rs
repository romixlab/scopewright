//! The panel files of a project.

use crate::{first, short};
use sw_capture::eventfull_store::Store;
use sw_data_api::{DataError, PathError};
use sw_panel_files::allow::{Wanted, wanted};
use sw_panel_files::file::{ENDING, FOLDER, PanelFile, READ_MAX, name_of};
use sw_panel_files::{PanelOwned, bind, faults};
use sw_panels_api::{
    PANEL_NAME_MAX, PANEL_USES_LISTED_MAX, PANELS_LISTED_MAX, PanelDeviceOwned, PanelEntryOwned, PanelErrorOwned, PanelListOwned,
    PanelPermission,
};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most entries of the folder that a list looks at.
const LOOKED_AT_MAX: Count<Item, u32> = Count::new(4_096);

/// The path of the panel `name`.
pub(crate) fn path(name: &str) -> String {
    format!("{FOLDER}{name}{ENDING}")
}

/// The bytes of the file of the panel `name`, at most [READ_MAX]: the reader refuses what has as many.
pub(crate) fn bytes(store: &Store, name: &str) -> Result<Vec<u8>, PanelErrorOwned> {
    let path = path(name);
    // a name with a folder in it is no panel
    if name_of(&path) != Some(name) {
        return Err(PanelErrorOwned::NoPanel);
    }
    let not_read = |why: String| PanelErrorOwned::NotRead { why: short(&why) };
    let blob = sw_data::files::find(store, &path).map_err(|error| match error {
        DataError::Path { why: PathError::NothingThere | PathError::Malformed } => PanelErrorOwned::NoPanel,
        other => not_read(other.to_string()),
    })?;
    let most = blob.len.min(u64::from(READ_MAX.get()));
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < most {
        let part = store.blob_at(&blob, Bytes::new(bytes.len() as u64)).map_err(|error| not_read(error.to_string()))?;
        if part.is_empty() {
            return Err(not_read("the file ends before its length".to_owned()));
        }
        bytes.extend(part);
    }
    Ok(bytes)
}

/// The panel `name`.
pub(crate) fn panel(store: &Store, name: &str) -> Result<PanelOwned, PanelErrorOwned> {
    faults::read_all(&bytes(store, name)?).map_err(|faults| {
        let first = faults.into_iter().next().expect("a text that does not read has a fault");
        PanelErrorOwned::BadText { line: first.line, column: first.column, why: short(&first.why) }
    })
}

/// The panels of the project, and what each sets and calls. Each is told as [PanelPermission::NotNeeded] until the host was
/// asked.
pub(crate) fn list(store: &Store) -> (PanelListOwned, Vec<Vec<Wanted>>) {
    let page = store.paths_below(FOLDER, None, LOOKED_AT_MAX);
    let names: Vec<&str> = page
        .paths
        .iter()
        .filter_map(|path| name_of(path))
        .filter(|name| name.len() <= PANEL_NAME_MAX)
        .collect();
    let (panels, wanted): (Vec<_>, Vec<_>) = names.iter().take(PANELS_LISTED_MAX).map(|name| entry(store, name)).unzip();
    let list = PanelListOwned { left_out: past(&names, PANELS_LISTED_MAX), panels: first(panels) };
    (list, wanted)
}

fn entry(store: &Store, name: &str) -> (PanelEntryOwned, Vec<Wanted>) {
    let mut entry = PanelEntryOwned {
        name: short(name),
        title: None,
        trouble: None,
        devices: first([]),
        sets: first([]),
        left_out: Count::new(0),
        permission: PanelPermission::NotNeeded,
    };
    let bytes = match bytes(store, name) {
        Ok(bytes) => bytes,
        Err(why) => {
            entry.trouble = Some(short(&why.to_string()));
            return (entry, Vec::new());
        }
    };
    let mut file = PanelFile::default();
    file.take(&bytes);
    entry.trouble = file.trouble().map(short);
    let Some(panel) = file.panel() else {
        return (entry, Vec::new());
    };
    let (devices, wanted) = (bind::devices(panel), wanted(panel));
    entry.title = Some(short(&panel.title));
    let (devices_past, lines_past) = (past(&devices, PANEL_USES_LISTED_MAX), past(&wanted, PANEL_USES_LISTED_MAX));
    entry.left_out = Count::new(devices_past.get().saturating_add(lines_past.get()));
    entry.devices = first(devices.iter().map(|device| PanelDeviceOwned { id: short(&device.id), api: short(&device.api) }));
    entry.sets = first(wanted.iter().map(|one| short(&one.line())));
    (entry, wanted)
}

/// How many of `all` come after the first `most`.
fn past<T>(all: &[T], most: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(all.len().saturating_sub(most)).unwrap_or(u32::MAX))
}

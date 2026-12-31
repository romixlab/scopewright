//! The entries of modules in the menu of a table of the list (DATA-25).

use super::Shown;
use crate::acts::Act;
use crate::finder::Place;
use crate::inspect::Inspector;
use crate::module_menu::{self, ModuleMenu, OnTable};
use crate::wish::DataWish;
use egui::Ui;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::EntryKindOwned;

/// What the page holds that says which entries fit a table: the entries of modules, the list as last read, and the entry picked.
pub(super) type Known<'p> = (Option<&'p ModuleMenu>, Option<&'p Shown>, &'p Inspector);

/// Draws the entries that fit the table at `path` in its menu, and tells what was chosen; nothing for an entry that is no
/// table of the project.
pub(super) fn ui((menu, shown, inspector): Known<'_>, ui: &mut Ui, path: &DataPathOwned) -> Option<DataWish> {
    let (menu, shown) = (menu?, shown?);
    let entry = shown.entries.iter().find(|entry| entry.path == *path)?;
    let EntryKindOwned::Table { columns: held, .. } = &entry.kind else {
        return None;
    };
    if shown.place != Place::Project {
        return None;
    }
    let read = inspector.columns_of(path);
    let columns: Vec<_> = read
        .unwrap_or_default()
        .iter()
        .map(|info| (info.column.name.0.as_str(), info.column.unit.as_str()))
        .collect();
    let on = OnTable {
        is_whole: read.is_some_and(|read| u32::try_from(read.len()).is_ok_and(|read| read >= held.get())),
        columns: &columns,
        step_off: Act::Step.off_for(Some(entry), &shown.place),
        export_off: Act::Export.off_for(Some(entry), &shown.place),
    };
    menu.ui(ui, &on).map(|chosen| module_menu::wish(path.clone(), chosen))
}

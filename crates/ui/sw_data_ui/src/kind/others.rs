//! The other tables of the project that a chart takes columns of: the same run on another day, a reference.
//!
//! The chart keeps them by the columns it takes. Here they are listed and opened, for the menus of the inputs to show their
//! columns; what the chart is made of is read anew each time.

use super::brief;
use crate::map::opens_to;
use crate::reading::{Reader, Reading};
use egui::{Button, Ui};
use eventfull_core::PathContentOwned;
use eventfull_dataset::TableSource;
use eventfull_dataset::stored::DatasetOwned;
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_api::sw_api_types::DataRoot;
use sw_chart_tables::{FileError, stored};
use sw_panels::{shown, shown_name};
use ve_theme::props::{Group, hint, notice};
use ve_theme::{ActionButton, Tip, Tone};
use ww_si::Count;

/// The most tables the menu lists.
const LISTED_MAX: u32 = 1_000;
/// The most tables beside its own that a chart takes columns of.
const TABLES_MAX: usize = 16;
/// The share of the window that the menu may take before it scrolls.
const HEIGHT_SHARE: f32 = 0.5;

const TITLE: &str = "Other tables";
const ABOUT: &str = "Tables of the project whose columns this chart can take beside its own: the same run on another day, a reference.";
const ADD: &str = "Add a table";

/// A table whose columns the inputs can take.
pub(super) struct Other {
    pub(super) path: String,
    pub(super) table: Result<Arc<dyn TableSource>, String>,
}

/// The other tables of a chart.
pub(super) struct Others {
    /// The project that holds them; without one a chart has none.
    project: Option<Weak<Store>>,
    /// The tables of the project, and whether there are more.
    listing: Reading<(Vec<String>, bool)>,
    listed: Option<Result<(Vec<String>, bool), String>>,
    /// Those the person added; one that no input takes a column of is not saved.
    added: Vec<String>,
    /// The paths that were asked to be opened last.
    asked: Vec<String>,
    opening: Reading<Vec<Other>>,
    opened: Vec<Other>,
    is_menu_open: bool,
}

/// The table at `path` of `project`, for the making of a chart. It reads the disk.
pub(super) fn find(project: Option<&Weak<Store>>, path: &str) -> Result<Arc<dyn TableSource>, FileError> {
    let store = project.and_then(Weak::upgrade);
    let store = store.ok_or_else(|| FileError("no project is open to look for another table in".to_owned()))?;
    stored(&store, path)
}

/// The tables of `store` by path, at most [LISTED_MAX], and whether there are more entries.
fn tables_of(store: &Store) -> (Vec<String>, bool) {
    let page = store.paths_below(DataRoot::Data.prefix(), None, Count::new(LISTED_MAX));
    let is_table = |path: &String| match store.path_value(path).map(|value| value.content) {
        Some(PathContentOwned::Typed(item)) => matches!(DatasetOwned::from_item(&item), Ok(DatasetOwned::Table(_))),
        _ => false,
    };
    (page.paths.into_iter().filter(is_table).collect(), page.more)
}

impl Others {
    pub(super) fn new(reader: &Reader, project: Option<Weak<Store>>) -> Self {
        Self {
            project,
            listing: Reading::new(reader.clone()),
            listed: None,
            added: Vec::new(),
            asked: Vec::new(),
            opening: Reading::new(reader.clone()),
            opened: Vec::new(),
            is_menu_open: false,
        }
    }

    /// The project that holds them.
    pub(super) fn project(&self) -> Option<Weak<Store>> {
        self.project.clone()
    }

    /// Those that were opened, or why one was not.
    pub(super) fn opened(&self) -> &[Other] {
        &self.opened
    }

    /// Opens them again: the data of the project changed.
    pub(super) fn look_again(&mut self) {
        self.asked.clear();
    }

    /// Opens those that the inputs name, `used`, and those that were added. Never waits.
    pub(super) fn read(&mut self, used: &[&str]) {
        let added = self.added.iter().map(String::as_str).filter(|path| !used.contains(path));
        let wanted: Vec<String> = used.iter().copied().chain(added).map(str::to_owned).collect();
        if wanted != self.asked {
            self.opened.retain(|other| wanted.contains(&other.path));
            self.asked.clone_from(&wanted);
            let project = self.project.clone();
            let open = move |path: String| {
                let table = find(project.as_ref(), &path).map_err(|why| why.to_string());
                Other { path, table }
            };
            self.opening.ask(move || Ok(wanted.into_iter().map(open).collect()));
        }
        // one that was asked for before another was added is not all of them
        if let Some(Ok(opened)) = self.opening.poll()
            && opened.iter().map(|other| &other.path).eq(&self.asked)
        {
            self.opened = opened;
        }
        if let Some(listed) = self.listing.poll() {
            self.listed = Some(listed);
        }
    }

    /// The tables with a button that takes one out, and the menu that adds one. `used` are those the inputs name, `own` is
    /// the path of the chart's own.
    pub(super) fn ui(&mut self, ui: &mut Ui, used: &[&str], own: &str) {
        if self.project.is_none() {
            return;
        }
        Group::new(TITLE).tooltip(ABOUT).show(ui, |ui| {
            for other in &self.opened {
                let name = shown_name(brief(&other.path));
                ui.horizontal_wrapped(|ui| {
                    ui.label(name.as_str());
                    let off = used
                        .contains(&other.path.as_str())
                        .then_some("An input takes a column of it. Choose another one there first.");
                    let remove = ActionButton::new(format!("Remove {name}"), "Takes its columns out of the menus; the table stays.");
                    if ui.add(remove.disabled_because(off)).clicked() {
                        self.added.retain(|added| *added != other.path);
                    }
                });
                if let Err(why) = &other.table {
                    notice(ui, Tone::Crit, format!("{name} cannot be read: {}", shown(why)));
                }
            }
            if let Some(added) = self.menu(ui, own) {
                self.added.push(added);
            }
        });
    }

    /// The menu of the tables that are not taken yet; those beside the chart's own come first.
    fn menu(&mut self, ui: &mut Ui, own: &str) -> Option<String> {
        let off = (self.asked.len() >= TABLES_MAX).then_some("The chart has as many other tables as it can. Remove one first.");
        let height_points = ui.ctx().content_rect().height() * HEIGHT_SHARE;
        let folder = own.rsplit_once('/').map_or("", |(folder, _)| folder);
        let (mut is_open, listed, asked) = (false, self.listed.as_ref(), &self.asked);
        let chosen = opens_to(ui, (ADD, ABOUT), ("choose", off), height_points, |ui| {
            is_open = true;
            let (paths, has_more) = match listed {
                None => {
                    hint(ui, "Reading\u{2026}");
                    return None;
                }
                Some(Err(why)) => {
                    notice(ui, Tone::Crit, shown(why));
                    return None;
                }
                Some(Ok((paths, has_more))) => (paths, *has_more),
            };
            let is_free = |path: &&String| *path != own && !asked.contains(path);
            let is_beside = |path: &&String| path.rsplit_once('/').is_some_and(|(its, _)| its == folder);
            let (beside, others): (Vec<&String>, Vec<&String>) = paths.iter().filter(is_free).partition(is_beside);
            if beside.is_empty() && others.is_empty() {
                hint(ui, "The project has no other table.");
            }
            let mut chosen = None;
            for path in beside.into_iter().chain(others) {
                let name = shown_name(brief(path));
                let entry = ui.add(Button::selectable(false, name.as_str()));
                if Tip::new(name.as_str()).text("Its columns join the menus of the inputs").show(entry).clicked() {
                    chosen = Some(path.clone());
                }
            }
            if has_more {
                hint(ui, format!("These are of the first {LISTED_MAX} entries. Open the table and add this one there."));
            }
            chosen
        });
        if is_open && !self.is_menu_open {
            let project = self.project.clone();
            self.listing.ask(move || {
                let store = project.as_ref().and_then(Weak::upgrade).ok_or("The project is not open any more.")?;
                Ok(tables_of(&store))
            });
        }
        self.is_menu_open = is_open;
        chosen
    }
}

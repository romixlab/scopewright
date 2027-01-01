//! The other tables of the project that a chart takes columns of: the same run on another day, a reference.
//!
//! The chart keeps them by the columns it takes. Here they are listed and opened, for the menus of the inputs to show their
//! columns; what the chart is made of is read anew each time. The plot of a table opens the tables of its added curves here too.

use crate::controls::opens_to;
use crate::reading::{Reader, Reading};
use egui::{Button, Ui};
use eventfull_dataset::TableSource;
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_api::sw_api_types::DataRoot;
use sw_chart_tables::{FileError, LISTED_MAX, Listed, Other, listed, stored};
use sw_panels::{shown, shown_name};
use sw_plot_curves::table_name;
use ve_theme::props::{Group, hint, notice};
use ve_theme::{ActionButton, Tip, Tone};

/// The most tables beside its own that a chart takes columns of.
const TABLES_MAX: usize = 16;
/// The share of the window that the menu may take before it scrolls.
const HEIGHT_SHARE: f32 = 0.5;

const TITLE: &str = "Other tables";
const ABOUT: &str = "Tables of the project whose columns this chart can take beside its own: the same run on another day, a reference.";
const ADD: &str = "Add a table";
const NOT_OPEN: &str = "The project is not open any more.";

/// The tables of a project, and whether there are more.
pub(crate) type Listing = (Vec<Listed>, bool);

/// The other tables of a chart.
pub(crate) struct Others {
    /// The project that holds them; without one a chart has none.
    project: Option<Weak<Store>>,
    listing: Reading<Listing>,
    listed: Option<Result<Listing, String>>,
    /// Those the person added; one that no input takes a column of is not saved.
    added: Vec<String>,
    /// The paths that were asked to be opened last.
    asked: Vec<String>,
    opening: Reading<Vec<Other>>,
    opened: Vec<Other>,
    is_menu_open: bool,
}

/// The table at `path` of `project`, for the making of a chart. It reads the disk.
pub(crate) fn find(project: Option<&Weak<Store>>, path: &str) -> Result<Arc<dyn TableSource>, FileError> {
    let store = project.and_then(Weak::upgrade);
    let store = store.ok_or_else(|| FileError("no project is open to look for another table in".to_owned()))?;
    stored(&store, path)
}

/// Those of the tables that are free to take, the ones in the folder of `own` first.
pub(crate) fn free<'l>((tables, _): &'l Listing, is_free: impl Fn(&str) -> bool, own: &str) -> Vec<&'l Listed> {
    let folder = |path: &str| path.rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_owned());
    let beside = folder(own);
    let free = tables.iter().filter(|table| is_free(&table.path));
    let (mut found, others): (Vec<&Listed>, Vec<&Listed>) = free.partition(|table| folder(&table.path) == beside);
    found.extend(others);
    found
}

/// What a menu of the tables `free` of a listing says under them: there are none, or the project `has_more`.
pub(crate) fn under(ui: &mut Ui, free: &[&Listed], has_more: bool) {
    if free.is_empty() {
        hint(ui, "The project has no other table.");
    }
    if has_more {
        hint(ui, format!("These are of the first {LISTED_MAX} entries. Open the table and add this one there."));
    }
}

/// The entries of the menu for those of `tables` that are free to take; the one that was clicked.
fn entries(ui: &mut Ui, tables: &Listing, is_free: impl Fn(&str) -> bool, own: &str) -> Option<String> {
    let mut chosen = None;
    let free = free(tables, is_free, own);
    for Listed { path, .. } in &free {
        let name = shown_name(table_name(path));
        let entry = ui.add(Button::selectable(false, name.as_str()));
        if Tip::new(name.as_str()).text("Its columns join the menus of the inputs").show(entry).clicked() {
            chosen = Some(path.clone());
        }
    }
    under(ui, &free, tables.1);
    chosen
}

impl Others {
    pub(crate) fn new(reader: &Reader, project: Option<Weak<Store>>) -> Self {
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

    /// Those that are open, for a picture, which opens no others.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn still(&self, reader: &Reader) -> Self {
        Self {
            asked: self.asked.clone(),
            opened: self.opened.clone(),
            ..Self::new(reader, self.project.clone())
        }
    }

    /// The project that holds them.
    pub(crate) fn project(&self) -> Option<Weak<Store>> {
        self.project.clone()
    }

    /// Those that were opened, or why one was not.
    pub(crate) fn opened(&self) -> &[Other] {
        &self.opened
    }

    /// Opens them again: the data of the project changed.
    pub(crate) fn look_again(&mut self) {
        self.asked.clear();
    }

    /// Opens those that the inputs name, `used`, and those that were added; whether others are open since. Never waits.
    pub(crate) fn read(&mut self, used: &[&str]) -> bool {
        let mut has_changed = false;
        let added = self.added.iter().map(String::as_str).filter(|path| !used.contains(path));
        let wanted: Vec<String> = used.iter().copied().chain(added).map(str::to_owned).collect();
        if wanted != self.asked {
            let count = self.opened.len();
            self.opened.retain(|other| wanted.contains(&other.path));
            has_changed = self.opened.len() != count;
            self.asked.clone_from(&wanted);
            let project = self.project.clone();
            self.opening.ask(move || {
                let store = project.as_ref().and_then(Weak::upgrade);
                Ok(wanted.into_iter().map(|path| Other::open(store.as_deref(), path)).collect())
            });
        }
        // one that was asked for before another was added is not all of them
        if let Some(Ok(opened)) = self.opening.poll()
            && opened.iter().map(|other| &other.path).eq(&self.asked)
        {
            let is_as_before = opened.len() == self.opened.len() && opened.iter().zip(&self.opened).all(|(now, was)| now.is_as(was));
            if !is_as_before {
                self.opened = opened;
                has_changed = true;
            }
        }
        if let Some(listed) = self.listing.poll() {
            self.listed = Some(listed);
        }
        has_changed
    }

    /// The tables with a button that takes one out, and the menu that adds one. `used` are those the inputs name, `own` is
    /// the path of the chart's own.
    pub(crate) fn ui(&mut self, ui: &mut Ui, used: &[&str], own: &str) {
        if self.project.is_none() {
            return;
        }
        Group::new(TITLE).tooltip(ABOUT).show(ui, |ui| {
            for other in &self.opened {
                let name = shown_name(table_name(&other.path));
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
        let (mut is_open, listed, asked) = (false, self.listed.as_ref(), &self.asked);
        let chosen = opens_to(ui, (ADD, ABOUT), ("choose", off), height_points, |ui| {
            is_open = true;
            match listed {
                None => drop(hint(ui, "Reading\u{2026}")),
                Some(Err(why)) => drop(notice(ui, Tone::Crit, shown(why))),
                Some(Ok(listed)) => return entries(ui, listed, |path| path != own && !asked.iter().any(|asked| asked == path), own),
            }
            None
        });
        self.list(is_open);
        chosen
    }

    /// Lists the tables of the project anew where a menu of them opens: `is_open` says whether one is open in this frame.
    pub(crate) fn list(&mut self, is_open: bool) {
        if is_open && !self.is_menu_open {
            let project = self.project.clone();
            self.listing.ask(move || {
                let store = project.as_ref().and_then(Weak::upgrade).ok_or(NOT_OPEN)?;
                Ok(listed(&store, DataRoot::Data.prefix()))
            });
        }
        self.is_menu_open = is_open;
    }

    /// The tables of the project as they were listed last, or why they were not; `None` before that.
    pub(crate) fn listed(&self) -> Option<&Result<Listing, String>> {
        self.listed.as_ref()
    }
}

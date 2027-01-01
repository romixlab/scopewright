//! The importers there are, as File, Import shows them, a dialog filters by them and a drop is sorted by them (FILE-26).
//! The app gives the list, which `data.importers` gives too, and gives it anew when a module comes or goes.
//!
//! Three importers have an action of their own, with an id that shortcuts may name: sounds, network captures and data files.
//! Every other one is an entry made of the list, in the menu and in the command palette. The menu shows those that make
//! tracks, then those that make tables, then those that keep a picture or a text as it is, each group with those of modules
//! last. The name of a module stands in the name of its importer, and a badge that the module can't write says whose it is.

use super::PickKind;
use super::any::ends_in;
use super::picker::{Ask, Filter};
use std::path::Path;
use sw_api::sw_data_api::{ImporterEntryOwned, ImporterMakes, ImporterState, StepRefOwned};
use sw_readers::{CAN_LOG, CSV, FST, GHW, PACKETS, SALEAE, SOUND, SOUND_RAW, VCD};
use ve_basics::actions::{Actions, DYNAMIC_ENTRIES_MAX, DynamicEntry, DynamicMenu};
use ve_theme::command_palette::Item as PaletteItem;

/// The group of the command palette with the importers that have no action of their own.
pub const IMPORTERS_GROUP: &str = "Importers";
/// Most importers of modules in the Import menu itself. More are in a menu of their own under it, all of them.
pub const MENU_MODULES_MAX: usize = 8;

/// The Import menu, and where in it stand the entries made of the list.
const IMPORT_MENU: &str = "File/Import";
/// The entries after the actions for sounds and captures.
const TRACKS_MENU: (&str, i32) = ("session.import_tracks", 14);
/// The entries after the action for data files.
const TABLES_MENU: (&str, i32) = ("data.import_tables", 16);
/// The entries that keep a file as it is, for the viewers of the Data page.
const KEPT_MENU: (&str, i32) = ("data.import_kept", 17);
/// The menus that hold the importers of modules where they are many, each as long as a menu can be.
const MODULE_MENUS: [(&str, &str); 4] = [
    ("data.import_modules", "File/Import/From modules"),
    ("data.import_modules_2", "File/Import/From modules (2)"),
    ("data.import_modules_3", "File/Import/From modules (3)"),
    ("data.import_modules_4", "File/Import/From modules (4)"),
];
/// The place of the first of [MODULE_MENUS].
const MODULES_ORDER: i32 = 19;

/// Why an importer of a module that waits is off.
const WAITS: &str = "Its module waits for you: allow it in the Settings window, on the page Module programs";
/// Why an importer is off in a browser.
const NOT_HERE: &str = "The web build does not have this importer: the desktop app does";

/// The filter of logs with the files that name their signals.
const LOGS_AND_SIGNALS: &str = "CAN logs and DBC files";
/// The ending of the files that name the signals of CAN frames (CAN-6). The app takes them, no importer does.
pub(super) const DBC: &str = "dbc";
/// The endings of projects and saved bug reports, which File, Open asks for.
const OPENED: [&str; 2] = ["wwt", "zip"];

/// An importer as it is shown.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    entry: ImporterEntryOwned,
    /// What a pick of it gives back.
    key: String,
    /// Its name, with that of its module.
    name: String,
    /// Its name in a menu.
    title: String,
    help: String,
    /// Why it can't be used.
    off: Option<&'static str>,
}

impl Row {
    fn new(entry: ImporterEntryOwned) -> Self {
        let StepRefOwned { module, id } = &entry.importer;
        let key = format!("{}/{}", module.as_str(), id.as_str());
        let label = if entry.says_label.is_empty() {
            id.as_str()
        } else {
            entry.says_label.as_str()
        };
        let makes = match entry.makes {
            ImporterMakes::Tracks => "It makes tracks on the timeline",
            ImporterMakes::Tables => "It makes tables of the project",
            ImporterMakes::Both => "It makes tracks and tables",
            ImporterMakes::File => "The project keeps the file as it is",
            ImporterMakes::Unknown(_) => "What it makes is not known to this version",
        };
        let about = entry.says_about.as_str();
        let (name, help) = match &entry.module {
            None => (label.to_owned(), format!("{about}. {makes}")),
            Some(of) => {
                let whose = if of.says_label.is_empty() {
                    module.as_str()
                } else {
                    of.says_label.as_str()
                };
                let help = format!("From the module {whose} {}, which says: {about}\n{makes}", of.says_version.as_str());
                (format!("{label}, from {whose}"), help)
            }
        };
        let off = match entry.state {
            ImporterState::Ready | ImporterState::WindowOnly => None,
            ImporterState::Waits => Some(WAITS),
            ImporterState::NotHere | ImporterState::Unknown(_) => Some(NOT_HERE),
        };
        Self { title: format!("{name}…"), entry, key, name, help, off }
    }

    /// Whether it is the importer `id` of the app itself.
    fn is(&self, id: &str) -> bool {
        self.is_own() && self.entry.importer.id.as_str() == id
    }

    const fn is_own(&self) -> bool {
        self.entry.module.is_none()
    }

    fn makes_tracks(&self) -> bool {
        matches!(self.entry.makes, ImporterMakes::Tracks | ImporterMakes::Both)
    }

    fn makes_tables(&self) -> bool {
        matches!(self.entry.makes, ImporterMakes::Tables | ImporterMakes::Both)
    }

    /// Whether it keeps its files as they are.
    fn keeps(&self) -> bool {
        self.entry.makes == ImporterMakes::File
    }

    /// Whether an action of the Import menu is for it.
    fn has_action(&self) -> bool {
        [SOUND, PACKETS, CSV].into_iter().any(|id| self.is(id))
    }

    /// The extensions of its files.
    fn endings(&self) -> impl Iterator<Item = &str> {
        self.entry.says_extensions.iter().map(|ending| ending.as_str())
    }

    /// Its files, under its name.
    fn filter(&self) -> Filter {
        Filter::new(self.name.clone(), self.endings())
    }

    /// What a pick of it is asked for with.
    fn ask(&self) -> Ask {
        let own = self.filter();
        // a DBC file picked with a log is offered for its buses
        let (kind, more) = if self.is(CAN_LOG) {
            let both = Filter::new(LOGS_AND_SIGNALS, self.endings().chain([DBC]));
            (PickKind::Packets, vec![both, dbc_files()])
        } else {
            (PickKind::Importer, Vec::new())
        };
        Ask {
            kind,
            title: format!("Import with {}", self.name),
            filters: [own].into_iter().chain(more).chain([all_files()]).filter(Filter::has_endings).collect(),
        }
    }

    /// Whether the session opens its files by itself, without a window that asks how they are read.
    fn opens_at_once(&self) -> bool {
        self.is_own() && self.makes_tracks() && ![SOUND_RAW, VCD, FST, GHW, SALEAE].iter().any(|reader| self.is(reader))
    }

    fn menu_entry(&self, blocked: Option<&'static str>) -> DynamicEntry {
        let badge = match (self.is_own(), self.entry.makes) {
            (false, _) => "module",
            (true, ImporterMakes::Tracks) => "tracks",
            (true, ImporterMakes::Tables) => "tables",
            (true, ImporterMakes::Both) => "tracks, tables",
            (true, ImporterMakes::File) => "kept",
            (true, ImporterMakes::Unknown(_)) => "",
        };
        let entry = DynamicEntry::new(&*self.key, &*self.title).mark(badge).tooltip(&*self.help);
        match self.off.or(blocked) {
            Some(why) => entry.disabled_because(why),
            None => entry,
        }
    }
}

/// An importer the person chose.
#[derive(Debug, Clone)]
pub(crate) struct Chosen {
    /// Which, as a command names it.
    pub(crate) importer: StepRefOwned,
    /// What its file is asked for with.
    pub(crate) ask: Ask,
    /// Whether the session opens the file by itself; else the import window does, with this reader chosen.
    pub(crate) opens_at_once: bool,
    /// Whether the project keeps the file as it is.
    pub(crate) is_kept: bool,
}

/// The importers there are.
#[derive(Debug, Default)]
pub(crate) struct Importers {
    rows: Vec<Row>,
    endings: Endings,
}

impl Importers {
    pub(crate) fn new(list: Vec<ImporterEntryOwned>) -> Self {
        let rows: Vec<Row> = list.into_iter().map(Row::new).collect();
        let endings = Endings::of(&rows);
        Self { rows, endings }
    }

    /// What the names of files say.
    pub(crate) const fn endings(&self) -> &Endings {
        &self.endings
    }

    /// The importer a pick of `key` chose, or why it can't be used; `None` where it is there no more.
    pub(crate) fn chosen(&self, key: &str) -> Option<Result<Chosen, &'static str>> {
        let row = self.rows.iter().find(|row| row.key == key)?;
        Some(row.off.map_or_else(
            || {
                Ok(Chosen {
                    importer: row.entry.importer.clone(),
                    ask: row.ask(),
                    opens_at_once: row.opens_at_once(),
                    is_kept: row.keeps(),
                })
            },
            Err,
        ))
    }

    /// Puts the entries of the Import menu into `actions`, all off where `blocked` says why no file can be asked for.
    pub(crate) fn show_in(&self, actions: &mut Actions, blocked: Option<&'static str>) {
        let listed = || self.rows.iter().filter(|row| !row.has_action());
        let has_room = listed().filter(|row| !row.is_own()).count() <= MENU_MODULES_MAX;
        let in_menu = |row: &&Row| row.is_own() || has_room;
        let mut group = |(id, order): (&'static str, i32), is_in: &dyn Fn(&Row) -> bool| {
            let mut rows: Vec<&Row> = listed().filter(in_menu).filter(|row| is_in(row)).collect();
            rows.sort_by_key(|row| !row.is_own());
            let entries = rows.into_iter().map(|row| row.menu_entry(blocked));
            set(actions, DynamicMenu::new(id, IMPORT_MENU).order(order).entries(entries));
        };
        group(TRACKS_MENU, &Row::makes_tracks);
        group(TABLES_MENU, &|row| row.makes_tables() && !row.makes_tracks());
        group(KEPT_MENU, &Row::keeps);
        let others: Vec<&Row> = listed().filter(|row| !in_menu(row)).collect();
        let mut pages = others.chunks(DYNAMIC_ENTRIES_MAX);
        for ((id, menu), order) in MODULE_MENUS.into_iter().zip(MODULES_ORDER..) {
            let entries = pages.next().unwrap_or_default().iter().map(|row| row.menu_entry(blocked));
            set(actions, DynamicMenu::new(id, menu).order(order).entries(entries));
        }
    }

    /// The importers of the command palette that have no action, off where `blocked` says why no file can be asked for.
    pub(crate) fn palette(&self, blocked: Option<&'static str>) -> impl Iterator<Item = PaletteItem<'_>> {
        self.rows.iter().filter(|row| !row.has_action()).map(move |row| {
            let item = PaletteItem::new(&row.key, &row.title).help(&row.help);
            match row.off.or(blocked) {
                Some(why) => item.disabled_because(why),
                None => item,
            }
        })
    }

    /// What the person is asked for a file of `kind` with. The filter a dialog opens with stands first.
    pub(crate) fn ask(&self, kind: PickKind) -> Ask {
        let (title, filters) = match kind {
            PickKind::Project => ("Open a project or a bug report", vec![Filter::new("Projects and reports", OPENED)]),
            PickKind::Audio => ("Import an audio file", vec![self.sounds()]),
            PickKind::Packets => ("Import a capture", self.of_captures()),
            PickKind::Data => ("Import data files", self.of_data()),
            PickKind::Model => ("Import a robot or a mesh", of_models()),
            PickKind::File => ("Keep a file in the project", vec![all_files()]),
            PickKind::Any => ("Import files", self.of_any()),
            PickKind::Importer => ("Import a file", vec![all_files()]),
        };
        Ask {
            kind,
            title: title.to_owned(),
            filters: filters.into_iter().filter(Filter::has_endings).collect(),
        }
    }

    /// The importers that can be used.
    fn usable(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|row| row.off.is_none())
    }

    /// The files of the importers `is_in` says, called `label`.
    fn filter(&self, label: &str, is_in: impl Fn(&Row) -> bool) -> Filter {
        Filter::new(label, self.usable().filter(|row| is_in(row)).flat_map(Row::endings))
    }

    fn sounds(&self) -> Filter {
        self.filter("Sound files", |row| row.is(SOUND))
    }

    fn tables(&self) -> Filter {
        self.filter("Tables", Row::makes_tables)
    }

    fn packets(&self) -> Filter {
        self.filter("Network captures", |row| row.is(PACKETS))
    }

    fn can_logs(&self) -> Filter {
        self.filter("CAN logs", |row| row.is(CAN_LOG))
    }

    /// A filter for each importer of a module that `is_in` says, as many as the menu itself has room for.
    fn of_modules(&self, is_in: impl Fn(&Row) -> bool) -> impl Iterator<Item = Filter> {
        let rows = self.usable().filter(move |row| !row.is_own() && is_in(row));
        rows.take(MENU_MODULES_MAX).map(Row::filter)
    }

    /// The filters for captures and logs, with the DBC files beside them.
    fn of_captures(&self) -> Vec<Filter> {
        let logs = self.usable().filter(|row| row.is(PACKETS) || row.is(CAN_LOG));
        let both = Filter::new(LOGS_AND_SIGNALS, logs.flat_map(Row::endings).chain([DBC]));
        vec![self.packets(), self.can_logs(), both, dbc_files(), all_files()]
    }

    /// The filters for files with tables.
    fn of_data(&self) -> Vec<Filter> {
        let modules = self.of_modules(Row::makes_tables);
        [self.tables()].into_iter().chain(modules).chain([all_files()]).collect()
    }

    /// The filters for every file there is an importer for, all of them first.
    fn of_any(&self) -> Vec<Filter> {
        // a list, so that the endings live no longer than those of the rows
        let models_too: Vec<&str> = sw_poses::import::endings().chain([DBC]).collect();
        let every = Filter::new("All that can be imported", self.usable().flat_map(Row::endings).chain(models_too));
        let kinds = [every, self.sounds(), self.tables(), self.packets(), self.can_logs(), dbc_files()];
        let is_named = |row: &Row| [SOUND, PACKETS, CAN_LOG].into_iter().any(|id| row.is(id)) || row.makes_tables();
        let others = self.usable().filter(|row| row.is_own() && !is_named(row)).map(Row::filter);
        let models = [models()];
        kinds
            .into_iter()
            .chain(others)
            .chain(models)
            .chain(self.of_modules(|_| true))
            .chain([all_files()])
            .collect()
    }
}

/// Puts `menu` into `actions`; one without entries goes away, as it would show a row that says so.
fn set(actions: &mut Actions, menu: DynamicMenu) {
    if menu.entry_list().is_empty() {
        actions.clear_dynamic(menu.id());
    } else {
        actions.set_dynamic(menu);
    }
}

/// Whether `id` is a menu made of the list.
pub(crate) fn is_menu(id: &str) -> bool {
    let modules = MODULE_MENUS.iter().map(|(menu, _)| *menu);
    [TRACKS_MENU.0, TABLES_MENU.0, KEPT_MENU.0].into_iter().chain(modules).any(|menu| menu == id)
}

/// The files that name the signals of CAN frames.
fn dbc_files() -> Filter {
    Filter::new("DBC files", [DBC])
}

/// Robots and meshes, by the endings no other file has.
fn models() -> Filter {
    Filter::new("Robots and meshes", sw_poses::import::endings())
}

/// The filters for a robot or a mesh; an MJCF file mostly ends as any XML does.
fn of_models() -> Vec<Filter> {
    let xml = sw_poses::import::XML_ENDING;
    vec![
        Filter::new("Robots and meshes", sw_poses::import::endings().chain([xml])),
        all_files(),
    ]
}

/// The filter that hides nothing: an instrument may end its files in anything.
fn all_files() -> Filter {
    Filter::new("All files", ["*"])
}

/// What the ending of a file's name says of it, by the importers there are.
#[derive(Debug, Clone, Default)]
pub(crate) struct Endings {
    /// Sound files.
    sounds: Vec<String>,
    /// What the session opens by itself, sounds among them.
    opened: Vec<String>,
    /// A log of a CAN bus or a table: the first lines tell.
    either: Vec<String>,
    /// What an importer takes in a window.
    in_window: Vec<String>,
}

impl Endings {
    fn of(rows: &[Row]) -> Self {
        let of = |is_in: &dyn Fn(&Row) -> bool| -> Vec<String> {
            let rows = rows.iter().filter(|row| is_in(row));
            rows.flat_map(Row::endings).map(str::to_owned).collect()
        };
        let tables = of(&|row| row.is_own() && row.makes_tables());
        // where a table may end the same, a module that reads such files changes nothing
        let (either, opened) = of(&Row::opens_at_once).into_iter().partition(|ending| tables.contains(ending));
        Self {
            sounds: of(&|row| row.is(SOUND)),
            opened,
            either,
            in_window: of(&|row| row.off.is_none() && !row.opens_at_once()),
        }
    }

    /// Whether `file` is a sound file by its name.
    pub(crate) fn is_sound(&self, file: &Path) -> bool {
        ends_in(file, &self.sounds)
    }

    /// Whether a drop of `file` opens it, by its name: a project, a bug report, or what the session reads by itself.
    pub(crate) fn opens(&self, file: &Path) -> bool {
        ends_in(file, &OPENED) || ends_in(file, &self.opened)
    }

    /// Whether `file` may be a log of a CAN bus or a table by its name.
    pub(crate) fn is_either(&self, file: &Path) -> bool {
        ends_in(file, &self.either)
    }

    /// Whether an importer takes `file` in a window, by its name.
    pub(crate) fn is_for_window(&self, file: &Path) -> bool {
        !self.opens(file) && !self.is_either(file) && ends_in(file, &self.in_window)
    }
}

#[cfg(test)]
mod tests;

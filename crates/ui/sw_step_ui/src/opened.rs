//! The tables of a tile: what lies at each path, followed while the tile is open.

use super::StepView;
use super::tables::TABLES_MAX;
use egui::Ui;
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_data_ui::{Followed, InFront, Look, Opened};
use sw_panels::Api;
use sw_plot_ui::{OpenTable, Reader, name_of};
use ve_theme::icons::ph;
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_si::Count;
use ww_si::units::Item;

/// What lies at a path.
pub(super) enum Lies {
    Opening,
    Gone,
    /// A grid or a file, on which no step runs.
    NoTable,
    Table(OpenTable),
}

/// A path of the project, followed.
pub(super) struct Entry {
    pub(super) followed: Followed,
    pub(super) lies: Lies,
    /// The input that takes the table once it is open, where a person added it in the view.
    input: Option<u16>,
}

impl Entry {
    /// What `followed` follows, for the `input` of a view where one asked.
    pub(super) const fn new(followed: Followed, input: Option<u16>) -> Self {
        Self { followed, lies: Lies::Opening, input }
    }

    /// Takes what a look at the path found. Whether something else lies there than before.
    fn take(&mut self, look: Look) -> bool {
        self.lies = match look {
            Look::Same => return false,
            Look::Gone => Lies::Gone,
            Look::Other(Opened::Grid(_) | Opened::File(_)) => Lies::NoTable,
            Look::Other(Opened::Table(rows)) => Lies::Table(OpenTable::new(self.followed.at().clone(), rows)),
        };
        true
    }

    /// Takes what is new at the path; never waits. Whether something else lies there than before.
    pub(super) fn poll(&mut self, ctx: &egui::Context) -> bool {
        let looks = self.followed.poll(ctx);
        looks.into_iter().fold(false, |is_other, look| self.take(look) || is_other)
    }

    pub(super) const fn table(&self) -> Option<&OpenTable> {
        match &self.lies {
            Lies::Table(table) => Some(table),
            Lies::Opening | Lies::Gone | Lies::NoTable => None,
        }
    }

    /// Why no step runs on it; `None` where one does.
    pub(super) fn off(&self) -> Option<&'static str> {
        match &self.lies {
            Lies::Table(_) => None,
            Lies::Opening if self.followed.has_failed() => Some("It could not be read."),
            Lies::Opening => Some("It is being opened."),
            Lies::Gone => Some("Nothing lies at its path any more."),
            Lies::NoTable => Some("A step runs on a table, and this entry is none."),
        }
    }
}

/// The entries of a tile, at least one.
pub(super) struct Entries {
    api: Api,
    reader: Reader,
    in_front: Arc<InFront>,
    all: Vec<Entry>,
}

impl Entries {
    /// What lies at `paths` of the project that `in_front` tells, each path once and no more than a step takes.
    pub(super) fn new(api: Api, reader: Reader, in_front: InFront, paths: Vec<DataPathOwned>) -> Self {
        let mut entries = Self { api, reader, in_front: Arc::new(in_front), all: Vec::new() };
        for path in paths {
            entries.add(path, None);
        }
        entries
    }

    /// Where they lie, the first one first.
    pub(super) fn paths(&self) -> impl Iterator<Item = &DataPathOwned> {
        self.all.iter().map(|entry| &entry.followed.at().path)
    }

    /// The names, as the tab's title shows them.
    pub(super) fn names(&self) -> String {
        let names: Vec<String> = self.all.iter().map(|entry| name_of(entry.followed.at())).collect();
        names.join(", ")
    }

    /// The first one.
    pub(super) fn first(&self) -> Option<&Followed> {
        self.all.first().map(|entry| &entry.followed)
    }

    /// How many there are.
    pub(super) fn count(&self) -> Count<Item, u64> {
        Count::new(self.all.len() as u64)
    }

    /// The tables, once every entry is one.
    pub(super) fn tables(&self) -> Option<Vec<OpenTable>> {
        self.all.iter().map(|entry| entry.table().cloned()).collect()
    }

    /// Why no table can be added.
    pub(super) fn off_to_add(&self) -> Option<String> {
        (self.all.len() >= TABLES_MAX).then(|| format!("a result names {TABLES_MAX} tables at most. Take one out first."))
    }

    /// Follows the entry at `path` too, for the `input` of a view where one asked.
    pub(super) fn add(&mut self, path: DataPathOwned, input: Option<u16>) {
        if let Some(entry) = self.all.iter_mut().find(|entry| entry.followed.at().path == path) {
            entry.input = input;
        } else if self.all.len() < TABLES_MAX {
            let followed = Followed::new(self.api.clone(), self.reader.clone(), Arc::clone(&self.in_front), path);
            self.all.push(Entry::new(followed, input));
        }
    }

    /// Takes what is new at each path, and gives it to `view`. A view that is to close is taken away: its only table is
    /// none any more, or a program with the network would get another table than the one it was chosen for.
    pub(super) fn poll(&mut self, ctx: &egui::Context, view: &mut Option<Box<StepView>>) {
        let is_alone = self.all.len() == 1;
        for entry in &mut self.all {
            for look in entry.followed.poll(ctx) {
                if entry.take(look) {
                    tell(entry, view, is_alone);
                }
            }
            // a table that another input has already is open
            if let (Some(input), Some(table), Some(view)) = (entry.input, entry.table().cloned(), view.as_mut()) {
                entry.input = None;
                view.take_in(input, table);
            }
        }
    }

    /// Leaves the entries that `view` has no input for, but those on their way to it.
    pub(super) fn follow(&mut self, view: &StepView) {
        self.all.retain(|entry| entry.input.is_some() || view.has(entry.followed.at()));
    }

    /// Forgets which input asked for an entry: there is no view any more.
    pub(super) fn left(&mut self) {
        self.all.iter_mut().for_each(|entry| entry.input = None);
    }

    /// Says what keeps the only entry from being a table; nothing where it is one or there are several.
    pub(super) fn alone_ui(&self, ui: &mut Ui) {
        let [entry] = self.all.as_slice() else { return };
        match entry.lies {
            Lies::Opening if !entry.followed.has_failed() => drop(hint(ui, "Opening…")),
            Lies::Gone => entry.followed.gone_ui(ui),
            Lies::NoTable => drop(hint(ui, "A step runs on a table, and this entry is none.")),
            Lies::Opening | Lies::Table(_) => {}
        }
    }

    /// Says which entries could not be read.
    pub(super) fn failed_ui(&self, ui: &mut Ui) {
        self.all.iter().for_each(|entry| entry.followed.failed_ui(ui));
    }

    /// Says which tables are on their way to an input of the view, or can't get there, each to give up.
    pub(super) fn awaited_ui(&mut self, ui: &mut Ui) {
        let mut left = None;
        for (at, entry) in self.all.iter().enumerate().filter(|(_, entry)| entry.input.is_some()) {
            if row(ui, entry, None) {
                left = Some(at);
            }
        }
        if let Some(entry) = left.and_then(|at| self.all.get_mut(at)) {
            entry.input = None;
        }
    }

    /// The entries before a step is chosen, each to take out while there are others.
    pub(super) fn ui(&mut self, ui: &mut Ui) {
        let off = (self.all.len() == 1).then_some("it is the only table here. Add another one first.");
        let mut out = None;
        ui.strong("Tables");
        for (at, entry) in self.all.iter().enumerate() {
            if row(ui, entry, off) {
                out = Some(at);
            }
        }
        if let Some(at) = out {
            self.all.remove(at);
        }
    }
}

/// Tells `view` what lies at the path of `entry` now.
fn tell(entry: &Entry, view: &mut Option<Box<StepView>>, is_alone: bool) {
    let Some(open) = view.as_mut().filter(|view| view.has(entry.followed.at())) else {
        return;
    };
    match (&entry.lies, entry.off()) {
        (Lies::Table(_), _) if open.has_network() => *view = None,
        (Lies::Table(table), _) => open.renew(table.clone()),
        (_, Some(_)) if is_alone => *view = None,
        (_, Some(why)) => open.lose(entry.followed.at(), why),
        (_, None) => {}
    }
}

/// The name of `entry` with why it is none to run on, and the button that takes it out, `off` with a reason. Whether that was
/// clicked.
fn row(ui: &mut Ui, entry: &Entry, off: Option<&'static str>) -> bool {
    let (name, path) = (name_of(entry.followed.at()), sw_panels::shown(&entry.followed.at().path.0));
    ui.horizontal_wrapped(|ui| {
        let line = ui.label(name.as_str());
        Tip::new(path).text("A table the step runs on.").show(line);
        if let Some(why) = entry.off() {
            ui.muted_label(why);
        }
        let out = ActionButton::icon(ph::X, format!("Take out {name}"), "Leaves the table out. It stays in the project.");
        ui.add(out.disabled_because(off)).clicked()
    })
    .inner
}

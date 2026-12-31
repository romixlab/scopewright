//! What the file holds, and which of it is taken in under which name.

use super::super::target::path_of;
use super::tracks::{self, Tracks};
use super::words::length;
use eventfull_reader_api::{PartOwned, PartShapeOwned};
use eventfull_table_api::ConditionOwned;
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::{DataPathOwned, DataRoot};
use sw_data::import::Looked;
use sw_data::names::check;
use sw_data_api::CONDITIONS_MAX;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Why a grid is not taken in.
pub(super) const GRID_OFF: &str = "A grid can't be taken in yet: so far an import adds tables only";
/// Why a part of a later version is not taken in.
const UNKNOWN_OFF: &str = "This version does not know what it is, so it can't be taken in";

/// A part of the file that is taken in.
#[derive(Debug, Clone, PartialEq)]
pub struct PartTaken {
    /// Its place in what the reader found.
    pub part: Index<Item, u16>,
    /// Its path in the project.
    pub path: DataPathOwned,
    /// Its conditions, at most [CONDITIONS_MAX]: those the reader gives, then those the person added. Where they are too
    /// many, the last of the reader are left out, and the window says so.
    pub conditions: Vec<ConditionOwned>,
}

/// What becomes of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pick {
    is_taken: bool,
    /// Its name in the project as it is typed.
    name: String,
}

/// What a click or a key in the list of the parts does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    Take(usize, bool),
    TakeAll(bool),
    Name(usize, String),
    Show(usize),
    /// Shows it, and the list goes there.
    GoTo(usize),
}

/// What the last look found, and what the person picked of it.
pub(super) struct Holds {
    pub looked: Looked,
    /// What of the file goes onto the timeline, or why its recordings can't be taken in; `None` for a file of tables.
    pub tracks: Option<Result<Tracks, String>>,
    picks: Vec<Pick>,
    problems: Vec<Option<String>>,
    /// The names of the conditions of the tables taken, each with the place of the first that has it.
    conditions: BTreeMap<String, usize>,
    /// The part whose columns and rows are shown.
    pub shown: usize,
    /// The part the list goes to in the next frame.
    pub go_to: Option<usize>,
}

/// Why `part` can't be taken in.
pub(super) const fn off(part: &PartOwned) -> Option<&'static str> {
    match part.shape {
        PartShapeOwned::Table { .. } => None,
        PartShapeOwned::Grid { .. } => Some(GRID_OFF),
        PartShapeOwned::Unknown(_) => Some(UNKNOWN_OFF),
    }
}

/// How many conditions of `part` its table keeps beside the `added` ones of the person.
fn kept(part: &PartOwned, added: Count<Item, u64>) -> usize {
    let added = usize::try_from(added.get()).unwrap_or(usize::MAX);
    part.conditions.len().min(CONDITIONS_MAX.saturating_sub(added))
}

impl Holds {
    /// What a look found in a file called `stem`. What was picked `before` stays where the parts are the same.
    pub fn new(looked: Looked, stem: &str, before: Option<Self>) -> Self {
        let tracks = tracks::of(&looked.found, before.as_ref().and_then(|before| before.tracks.as_ref()));
        let before = before.filter(|before| {
            let (old, new) = (before.parts(), &looked.found.parts);
            old.len() == new.len() && old.iter().zip(new).all(|(old, new)| old.name == new.name && off(old) == off(new))
        });
        let (picks, shown) = before.map_or_else(|| (picks(&looked.found.parts, stem), 0), |before| (before.picks, before.shown));
        let mut holds = Self {
            tracks,
            looked,
            picks,
            problems: Vec::new(),
            conditions: BTreeMap::new(),
            shown,
            go_to: None,
        };
        holds.gather();
        holds.check();
        holds
    }

    pub fn parts(&self) -> &[PartOwned] {
        &self.looked.found.parts
    }

    /// How many tables there are, and how many of them are taken.
    pub fn tables(&self) -> (usize, usize) {
        let tables = self.parts().iter().filter(|part| off(part).is_none()).count();
        (tables, self.picks.iter().filter(|pick| pick.is_taken).count())
    }

    pub fn is_taken(&self, at: usize) -> bool {
        self.picks.get(at).is_some_and(|pick| pick.is_taken)
    }

    /// The name of the part at `at` in the project, as it is typed.
    pub fn name(&self, at: usize) -> &str {
        self.picks.get(at).map_or("", |pick| pick.name.as_str())
    }

    /// What keeps the part at `at` from being taken in as it is picked.
    pub fn problem_of(&self, at: usize) -> Option<&str> {
        self.problems.get(at)?.as_deref()
    }

    /// The first part something is wrong with.
    pub fn problem_at(&self) -> Option<usize> {
        self.problems.iter().position(Option::is_some)
    }

    /// Why nothing can be taken in.
    pub fn problem(&self) -> Option<String> {
        if let Some((at, why)) = self.problem_at().and_then(|at| Some((at, self.problem_of(at)?))) {
            return Some(format!("Table {}: {why}", at.saturating_add(1)));
        }
        match self.tables() {
            (0, _) if self.tracks.is_some() => Some("The file goes onto the timeline. Import it on its own".to_owned()),
            (0, _) => Some("The file holds no table that can be taken in".to_owned()),
            (_, 0) => Some("No table is taken. Take at least one".to_owned()),
            _ => None,
        }
    }

    /// Does what the person asked for. Whether it changes what is taken in.
    pub fn change(&mut self, change: Change) -> bool {
        match change {
            Change::Take(at, is_taken) => {
                self.take(at, is_taken);
                self.gather();
            }
            Change::TakeAll(is_taken) => {
                (0..self.picks.len()).for_each(|at| self.take(at, is_taken));
                self.gather();
            }
            Change::Name(at, name) => {
                if let Some(pick) = self.picks.get_mut(at) {
                    pick.name = name;
                }
            }
            Change::Show(at) => {
                self.shown = at;
                return false;
            }
            Change::GoTo(at) => {
                (self.shown, self.go_to) = (at, Some(at));
                return false;
            }
        }
        self.check();
        true
    }

    fn take(&mut self, at: usize, is_taken: bool) {
        let is_table = self.parts().get(at).is_some_and(|part| off(part).is_none());
        if let Some(pick) = self.picks.get_mut(at).filter(|_| is_table) {
            pick.is_taken = is_taken;
        }
    }

    /// Finds again which conditions the tables taken have.
    fn gather(&mut self) {
        let mut conditions = BTreeMap::new();
        for (at, part) in self.looked.found.parts.iter().enumerate().filter(|(at, _)| self.is_taken(*at)) {
            // the person may add again what is left out
            for condition in part.conditions.iter().take(CONDITIONS_MAX) {
                conditions.entry(condition.name.clone()).or_insert(at);
            }
        }
        self.conditions = conditions;
    }

    /// The tables taken that go without some of their conditions where the person added `added`, each with how many.
    pub fn cut(&self, added: Count<Item, u64>) -> Vec<(usize, usize)> {
        let taken = self.parts().iter().enumerate().filter(|(at, _)| self.is_taken(*at));
        let left_out = taken.map(|(at, part)| (at, part.conditions.len().saturating_sub(kept(part, added))));
        left_out.filter(|(_, left_out)| *left_out > 0).collect()
    }

    /// Why the conditions `added` can't be added to each table taken.
    pub fn clash(&self, added: &[ConditionOwned]) -> Option<String> {
        let (name, at) = added.iter().find_map(|added| self.conditions.get_key_value(&added.name))?;
        let (name, place) = (sw_panels::shown_name(name), at.saturating_add(1));
        Some(format!("Table {place} has a condition \"{name}\" from the file already. Change the one you added"))
    }

    /// Finds again what is wrong with the names.
    fn check(&mut self) {
        let mut named: BTreeMap<&str, usize> = BTreeMap::new();
        for pick in self.picks.iter().filter(|pick| pick.is_taken) {
            *named.entry(pick.name.as_str()).or_default() += 1;
        }
        let problem = |pick: &Pick| {
            if named.get(pick.name.as_str()).is_some_and(|times| *times > 1) && !pick.name.trim().is_empty() {
                return Some("Another table gets this name. Change one of them".to_owned());
            }
            path_of(DataRoot::Data, &pick.name).err()
        };
        let problems = self.picks.iter().map(|pick| pick.is_taken.then(|| problem(pick)).flatten()).collect();
        self.problems = problems;
    }

    /// What is taken in, with the conditions `added` to each; the error is a sentence without its full stop.
    pub fn taken(&self, added: &[ConditionOwned]) -> Result<Vec<PartTaken>, String> {
        if let Some(why) = self.clash(added) {
            return Err(why);
        }
        let taken = self.parts().iter().zip(&self.picks).enumerate().filter(|(_, (_, pick))| pick.is_taken);
        let part = |(at, (part, pick)): (usize, (&PartOwned, &Pick))| {
            let place = at.saturating_add(1);
            let at = u16::try_from(at).map_err(|error| format!("Table {place} is past the most a file holds: {error}"))?;
            Ok(PartTaken {
                part: Index::new(at),
                path: path_of(DataRoot::Data, &pick.name)?,
                conditions: part.conditions.iter().take(kept(part, Count::new(length(added)))).chain(added).cloned().collect(),
            })
        };
        taken.map(part).collect()
    }
}

/// Every table taken, each under a name of its own: that of the file for the only one, else that of the part in a folder
/// named as the file. A name that can't be used is not offered in part: the part's place stands for it.
fn picks(parts: &[PartOwned], stem: &str) -> Vec<Pick> {
    let is_only = parts.iter().filter(|part| off(part).is_none()).count() == 1;
    let mut used = BTreeSet::new();
    let pick = |(at, part): (usize, &PartOwned)| {
        if off(part).is_some() {
            return Pick { is_taken: false, name: String::new() };
        }
        let own = || check(part.name.trim()).map_or_else(|_| format!("table {}", at.saturating_add(1)), |name| name.as_str().to_owned());
        let offered = match (is_only, stem.is_empty()) {
            (true, false) => stem.to_owned(),
            (false, false) => format!("{stem}/{}", own()),
            (_, true) => own(),
        };
        // too long with its folder
        let by_place = || format!("table {}", at.saturating_add(1));
        let is_usable = |name: &str| path_of(DataRoot::Data, name).is_ok();
        let mut offered = if is_usable(&offered) { offered } else { by_place() };
        let mut name = offered.clone();
        let mut times = 1_usize;
        while !used.insert(name.clone()) {
            times = times.saturating_add(1);
            name = format!("{offered} {times}");
            // too long with its number
            if !is_usable(&name) {
                (offered, times) = (by_place(), 1);
                name.clone_from(&offered);
            }
        }
        Pick { is_taken: true, name }
    };
    parts.iter().enumerate().map(pick).collect()
}

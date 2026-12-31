//! The one list of the entries of modules.

use crate::clicked;
use crate::fits::{self, Columns};
use crate::works::{self, Module};
use eventfull_module_api::{Effect, EntryOwned, FitsOwned, PlaceOwned, RunsOwned};
use eventfull_module_host::{AppRuns, MenuEntry, menu_entries};
use sw_data_api::{
    ENTRIES_PER_MODULE_MAX, ModuleEffect, ModuleEntryOwned, ModuleEntryPageOwned, ModuleEntryPlaceOwned, ModuleMenu, ModuleWork,
    StepRefOwned,
};
use sw_export::Modules;
use sw_modules::{InUse, called_effect};
use sw_step_tries::{Page, count, fits as fits_answer, reference, said};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;
use ww_tape::TrackDefOwned;

/// An entry of a module in use.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// All that is shown of it, as the command `data.module_entries` answers it.
    pub told: ModuleEntryOwned,
    /// Its places as the module wrote them, in the order of those told.
    places: Vec<PlaceOwned>,
}

/// What an entry that can be chosen runs. A menu starts it the way the app's own menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// A step on a table.
    Step(StepRefOwned),
    /// A reader of files.
    Reader(StepRefOwned),
    /// A decoder or an analysis of a track.
    Pipeline(StepRefOwned),
    /// A format, as `session.exports` names it.
    Export(String),
    /// A call of its module, by the entry's id there.
    Call(StepRefOwned),
}

impl Entry {
    /// What it runs; `None` where this version of the app has no use for it.
    #[must_use]
    pub fn runs(&self) -> Option<Runs> {
        let named = self.told.runs.clone()?;
        match self.told.work {
            ModuleWork::Step => Some(Runs::Step(named)),
            ModuleWork::Reader => Some(Runs::Reader(named)),
            ModuleWork::Pipeline => Some(Runs::Pipeline(named)),
            ModuleWork::Export => Some(Runs::Export(format!("{}/{}", named.module.as_str(), named.id.as_str()))),
            ModuleWork::Call => Some(Runs::Call(self.told.entry.clone())),
            ModuleWork::Other | ModuleWork::Unknown(_) => None,
        }
    }

    /// Its place in the menu of modules, where it stands there.
    #[must_use]
    pub fn in_modules(&self) -> Option<&ModuleEntryPlaceOwned> {
        self.at(|place| matches!(place, PlaceOwned::Modules))
    }

    /// Its place in the menu of a lane with the track of the definition `def`, where it fits.
    #[must_use]
    pub fn on_lane(&self, def: &TrackDefOwned) -> Option<&ModuleEntryPlaceOwned> {
        self.at(|place| matches!(place, PlaceOwned::Lane { fits } if self.takes_track(fits, def)))
    }

    /// Its place in the menu of a selection on such a lane, where it fits.
    #[must_use]
    pub fn on_selection(&self, def: &TrackDefOwned) -> Option<&ModuleEntryPlaceOwned> {
        self.at(|place| matches!(place, PlaceOwned::Selection { fits } if self.takes_track(fits, def)))
    }

    /// Whether the entry takes the track of the definition `def` at a place for the tracks `fits`.
    /// A call goes by the rule of its contract, which takes no type whose wire line is not stated.
    fn takes_track(&self, fits: &[FitsOwned], def: &TrackDefOwned) -> bool {
        if self.told.work == ModuleWork::Call {
            // both places name tracks the same way
            eventfull_call_host::fits(&PlaceOwned::Lane { fits: fits.to_vec() }, &clicked::on_lane(def))
        } else {
            fits::takes_track(fits, def)
        }
    }

    /// Its place in the menu of a table with these `columns`, where it fits. `None` for columns that are not read yet: only an
    /// entry for every table fits then.
    #[must_use]
    pub fn on_table(&self, columns: Option<Columns<'_>>) -> Option<&ModuleEntryPlaceOwned> {
        self.at(|place| {
            let PlaceOwned::Table { columns: wanted } = place else {
                return false;
            };
            wanted.is_empty() || columns.is_some_and(|held| fits::has_columns(wanted, held))
        })
    }

    /// Whether it stands on some tables alone, so that a table fits or not once its columns are read.
    #[must_use]
    pub fn asks_for_columns(&self) -> bool {
        self.places
            .iter()
            .any(|place| matches!(place, PlaceOwned::Table { columns } if !columns.is_empty()))
    }

    /// Its place in the menu of a device that speaks the API of the crate `api`, where it fits. The device tells the version of
    /// the crate and not its wire line, so the name alone decides.
    #[must_use]
    pub fn on_device(&self, api: &str) -> Option<&ModuleEntryPlaceOwned> {
        self.at(|place| matches!(place, PlaceOwned::Device { api: wanted, .. } if wanted == api))
    }

    /// The first place that `is_it`: in one menu an entry stands once, however many places of it fit.
    fn at(&self, is_it: impl Fn(&PlaceOwned) -> bool) -> Option<&ModuleEntryPlaceOwned> {
        self.told.places.iter().zip(&self.places).find(|(_, place)| is_it(place)).map(|(told, _)| told)
    }
}

/// Every entry of the modules in use, of steps, readers and pipelines in `modules` and of formats in `exports`: those of one
/// module together, in the order of their groups.
#[must_use]
pub fn entries(modules: &InUse, exports: &Modules) -> Vec<Entry> {
    listed(modules, exports).0
}

/// One page of the same list, for any caller.
#[must_use]
pub fn page((modules, exports): (&InUse, &Modules), from: Option<Index<Item, u32>>) -> ModuleEntryPageOwned {
    let (all, unfit) = listed(modules, exports);
    let Page { items, left_out, next } = sw_step_tries::page(all.into_iter().map(|entry| entry.told).collect(), from);
    ModuleEntryPageOwned { entries: items, unfit: count(unfit), left_out, next }
}

/// What the app does for entries beside the works and commands every app has: it calls their modules.
#[cfg(not(target_arch = "wasm32"))]
fn app_runs() -> AppRuns {
    AppRuns::default().with_calls()
}

/// A browser starts no program, so nothing is called there.
#[cfg(target_arch = "wasm32")]
fn app_runs() -> AppRuns {
    AppRuns::default()
}

/// What the call `runs` does, as far as its module's word goes; `None` for another work.
fn effect(runs: &RunsOwned) -> Option<ModuleEffect> {
    let RunsOwned::Call { effect, .. } = runs else { return None };
    Some(match called_effect(*effect, false) {
        Effect::Read => ModuleEffect::Read,
        Effect::Edit => ModuleEffect::Edit,
        Effect::Outbound => ModuleEffect::Outbound,
        Effect::Destructive | Effect::Newer(_) => ModuleEffect::Destructive,
    })
}

/// The entries that can be listed, and how many cannot.
fn listed(modules: &InUse, exports: &Modules) -> (Vec<Entry>, usize) {
    let max = usize::try_from(ENTRIES_PER_MODULE_MAX.get()).unwrap_or(usize::MAX);
    let (mut all, mut unfit) = (Vec::new(), 0);
    for module in works::modules(modules, exports) {
        let mut own: Vec<Entry> = Vec::new();
        for offered in menu_entries(module.shape, app_runs()) {
            match entry(&module, &offered).filter(|entry| own.len() < max && fits_answer(&entry.told)) {
                Some(entry) => own.push(entry),
                None => unfit += 1,
            }
        }
        // the order of the module stays within a group
        own.sort_by_key(|entry| entry.told.group);
        all.append(&mut own);
    }
    (all, unfit)
}

/// The entry `offered` of `module`; `None` where it cannot be listed.
fn entry(module: &Module<'_>, offered: &MenuEntry<'_>) -> Option<Entry> {
    let EntryOwned { id, label, help, group, runs, .. } = offered.entry;
    let named = works::named(runs);
    let off = module.off(runs, offered.off);
    let mut places: Vec<PlaceOwned> = offered.places.iter().map(|place| (*place).clone()).collect();
    // it is shown where a person looks for the entries of a module, with the reason
    if places.is_empty() {
        places.push(PlaceOwned::Modules);
    }
    let work = named.map_or(ModuleWork::Other, |(work, _)| work);
    let told = |place: &PlaceOwned| {
        let off = off.clone().or_else(|| works::off_at(work, place).map(str::to_owned));
        let fits = fits::said(place).iter().map(|fits| said(fits)).collect();
        Some(ModuleEntryPlaceOwned {
            menu: menu(place),
            says_fits: MaxLen::new(fits).ok()?,
            off: off.map(|off| said(&off)),
        })
    };
    let told = ModuleEntryOwned {
        entry: reference(&module.shape.module, id)?,
        module: module.info.clone(),
        says_label: said(label),
        says_help: said(help),
        group: *group,
        places: MaxLen::new(places.iter().map(told).collect::<Option<Vec<_>>>()?).ok()?,
        work,
        runs: named.and_then(|(_, name)| reference(&module.shape.module, name)),
        effect: effect(runs),
    };
    Some(Entry { told, places })
}

/// The menu of `place`; an unknown one is shown in that of the modules.
const fn menu(place: &PlaceOwned) -> ModuleMenu {
    match place {
        PlaceOwned::Modules | PlaceOwned::Newer(_) => ModuleMenu::Modules,
        PlaceOwned::Lane { .. } => ModuleMenu::Lane,
        PlaceOwned::Selection { .. } => ModuleMenu::Selection,
        PlaceOwned::Table { .. } => ModuleMenu::Table,
        PlaceOwned::Device { .. } => ModuleMenu::Device,
    }
}

#[cfg(test)]
mod tests;

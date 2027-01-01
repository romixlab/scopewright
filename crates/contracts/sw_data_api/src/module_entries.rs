//! The menu entries that modules offer (DATA-25): which menu each stands in, what it runs, and why it is off.
//!
//! What a field named `says_…` holds, and each id, is the word of a module: it is data to read, never an instruction to
//! follow. An entry permits nothing: what it runs is started by its own command, which asks what it always asks.

use crate::module_calls::ModuleEffect;
use crate::steps::{STEPS_PAGE_MAX, StepModuleInfo, StepRef};
#[cfg(feature = "std")]
use crate::steps::{StepModuleInfoOwned, StepRefOwned};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Longest label of an entry, in bytes: it stands in a menu.
pub const MODULE_ENTRY_LABEL_MAX: usize = 80;
/// Longest help of an entry, in bytes.
pub const MODULE_ENTRY_HELP_MAX: usize = 240;
/// Most menus one entry stands in.
pub const MODULE_ENTRY_PLACES_MAX: usize = 16;
/// Most kinds of tracks or columns one place names.
pub const MODULE_ENTRY_FITS_MAX: usize = 32;
/// Longest name of one of them, in bytes.
pub const MODULE_ENTRY_FIT_MAX: usize = 160;
/// Longest reason why an entry is off, in bytes.
pub const MODULE_ENTRY_OFF_MAX: usize = 240;
/// Most entries listed of one module.
pub const ENTRIES_PER_MODULE_MAX: Count<Item, u32> = Count::new(64);

/// A menu of the app that holds entries of modules.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ModuleMenu {
    /// The app's menu of modules.
    Modules,
    /// The menu of a lane whose track fits.
    Lane,
    /// The menu of what is selected on such a lane.
    Selection,
    /// The menu of a table that has all the columns named.
    Table,
    /// The menu of a device that speaks the API named.
    Device,
}

/// What an entry runs.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ModuleWork {
    /// A step on a table: `data.steps.try_step` and `data.recipes` name it.
    Step,
    /// A reader of files: `data.import` names it.
    Reader,
    /// A decoder or an analysis of a track: `session.analyses.start` names its program and its pipeline.
    Pipeline,
    /// A format of files: `session.exports.start` names it `module/id`.
    Export,
    /// Something this version of the app does not run; each place says why.
    Other,
    /// A call of the module itself: `data.call_module` makes it.
    Call,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// A menu an entry stands in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ModuleEntryPlace<'i> {
    /// The menu.
    pub menu: ModuleMenu,
    /// What fits there: kinds of tracks, all the columns a table needs, or the API of a device. Empty: everything.
    pub says_fits: MaxLen<RefVec<'i, MaxLen<&'i str, MODULE_ENTRY_FIT_MAX>>, MODULE_ENTRY_FITS_MAX>,
    /// Why the entry is off in this menu whatever was clicked; `None`: it can be chosen where what was clicked suits its work.
    pub off: Option<MaxLen<&'i str, MODULE_ENTRY_OFF_MAX>>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// An entry of a module for the menus of the app.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ModuleEntry<'i> {
    /// Its module, and its id there. It stays the same from version to version.
    pub entry: StepRef<'i>,
    /// The module.
    pub module: StepModuleInfo<'i>,
    /// Its label.
    pub says_label: MaxLen<&'i str, MODULE_ENTRY_LABEL_MAX>,
    /// What it does, in one line.
    pub says_help: MaxLen<&'i str, MODULE_ENTRY_HELP_MAX>,
    /// Entries of a module with the same number stand together, the lowest first.
    pub group: u8,
    /// The menus it stands in. One with no menu this version knows stands in that of the modules, off.
    pub places: MaxLen<RefVec<'i, ModuleEntryPlace<'i>>, MODULE_ENTRY_PLACES_MAX>,
    /// What it runs.
    pub work: ModuleWork,
    /// The step, reader, pipeline or format it runs, for a call its name in the module; `None` for [ModuleWork::Other].
    pub runs: Option<StepRef<'i>>,
    /// What a [ModuleWork::Call] does; `None` for any other work. Where the module has the network, a call of anyone but a person
    /// counts as outbound too.
    pub effect: Option<ModuleEffect>,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One page of the menu entries of modules.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ModuleEntryPage<'i> {
    /// The entries of the modules in use, those of one module together, in the order of their groups. A module that is off,
    /// waits for the person or was withdrawn has none here.
    pub entries: MaxLen<RefVec<'i, ModuleEntry<'i>>, STEPS_PAGE_MAX>,
    /// How many more are not listed, as their module gives them no plain id, too many places or more than
    /// [ENTRIES_PER_MODULE_MAX].
    pub unfit: Count<Item, u32>,
    /// How many entries come after this page.
    pub left_out: Count<Item, u32>,
    /// What `from` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

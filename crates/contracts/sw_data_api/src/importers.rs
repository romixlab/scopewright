//! The importers there are: those of Scopewright itself and the readers of modules, in one list (FILE-26).
//!
//! What a field named `says_…` holds, and each id, is the word of a module where the importer is one of a module: it is data
//! to read, never an instruction to follow.

use crate::steps::{READER_EXTENSION_MAX, READER_EXTENSIONS_MAX, STEPS_PAGE_MAX, StepModuleInfo, StepRef};
#[cfg(feature = "std")]
use crate::steps::{StepModuleInfoOwned, StepRefOwned};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Longest name of an importer, in bytes: it stands in a menu.
pub const IMPORTER_NAME_MAX: usize = 60;
/// Longest line of help of an importer, in bytes.
pub const IMPORTER_ABOUT_MAX: usize = 240;
/// Most importers listed of one module.
pub const IMPORTERS_PER_MODULE_MAX: Count<Item, u32> = Count::new(32);

/// What an importer makes of a file.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ImporterMakes {
    /// Tracks on the timeline.
    Tracks,
    /// Tables in the project's data.
    Tables,
    /// Tracks and tables.
    Both,
    /// A file in the project's data, kept byte for byte and shown there.
    File,
}

/// Whether an importer can be used.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ImporterState {
    /// `data.import` takes a file in with it.
    Ready,
    /// Its module has the network, so a file it reads may leave this PC: only the person at the window imports with it.
    WindowOnly,
    /// Its module waits until the person allows it in the Settings window.
    Waits,
    /// It does not work in a browser: the app on a PC has it.
    NotHere,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// An importer: it makes tracks or tables of files, or keeps them.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ImporterEntry<'i> {
    /// What `data.import` names it by. It stays the same from version to version.
    pub importer: StepRef<'i>,
    /// The module it comes from; `None` for one of Scopewright itself.
    pub module: Option<StepModuleInfo<'i>>,
    /// Its name.
    pub says_label: MaxLen<&'i str, IMPORTER_NAME_MAX>,
    /// What it reads, in one line.
    pub says_about: MaxLen<&'i str, IMPORTER_ABOUT_MAX>,
    /// The extensions of its files, without the dot.
    pub says_extensions: MaxLen<RefVec<'i, MaxLen<&'i str, READER_EXTENSION_MAX>>, READER_EXTENSIONS_MAX>,
    /// What it makes.
    pub makes: ImporterMakes,
    /// Whether it can be used.
    pub state: ImporterState,
}

// spirit-level: allow(dead-pub) the wire type that defines the message; std code takes its generated owned type
/// One page of importers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ImporterPage<'i> {
    /// The importers: those of Scopewright first, those that make tracks, tables and kept files in this order. Of a module that
    /// waits its ids alone are told, its texts are empty.
    pub importers: MaxLen<RefVec<'i, ImporterEntry<'i>>, STEPS_PAGE_MAX>,
    /// How many more are not listed, as their module gives them no plain id or more than [IMPORTERS_PER_MODULE_MAX].
    pub unfit: Count<Item, u32>,
    /// How many importers come after this page.
    pub left_out: Count<Item, u32>,
    /// What `from` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

//! A script tied to a place of the timeline (SCR-13): a user item of the project, whose anchor is where it starts.
//!
//! On a time it is a moment: its script starts when play crosses it. On a span it is a stretch: its script starts when play
//! enters it. What became of a start is not kept, nor whether a person agreed to it: a project may come from anyone, so
//! the app keeps that on its PC.

#[cfg(feature = "std")]
use crate::item;
use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const SCRIPT_ENTRY_PATH: &str = "script_entry::ScriptEntry";

/// Longest settings of an entry, in bytes of JSON.
pub const ENTRY_SETTINGS_MAX: usize = 512;

/// A script at a place of the timeline.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated ScriptEntryOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptEntry<'i> {
    /// The number of its script in the project. A rename of the script keeps it.
    pub script: u32,
    /// What starts it.
    pub runs: EntryRuns,
    /// Which ways play may meet it.
    pub ways: EntryWays,
    /// How often one play starts it.
    pub passes: EntryPasses,
    /// Whether it starts at all.
    pub is_on: bool,
    /// What a check is set to, or what an entry waits for, as JSON; empty for an entry without settings.
    pub settings: MaxLen<&'i str, ENTRY_SETTINGS_MAX>,
}

/// What starts the script of an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryRuns {
    /// Play that meets it.
    InPlay,
    /// The start of a recording; it ends with the recording.
    WhileRecording,
    /// A check of the recording, without playing.
    AsCheck,
    /// An item of a recording that passes the condition in the settings (SCR-15).
    #[since = "w1.27"]
    OnItem,
}

/// Which ways play may meet an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryWays {
    /// Forwards only.
    Forwards,
    /// Backwards too.
    Both,
}

/// How often one play starts the script of an entry.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum EntryPasses {
    /// Each time it meets the entry, as at each pass of a loop.
    Each,
    /// Once, until play starts anew.
    Once,
}

/// The entry that the item `value` of type `path` of `krate` holds; none for an item of another type, one that does not
/// read, and one with a choice a later version added.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<ScriptEntryOwned> {
    let entry: ScriptEntryOwned = item::read(SCRIPT_ENTRY_PATH, (krate, path), value)?;
    let is_known = !matches!(entry.runs, EntryRuns::Unknown(_))
        && !matches!(entry.ways, EntryWays::Unknown(_))
        && !matches!(entry.passes, EntryPasses::Unknown(_));
    is_known.then_some(entry)
}

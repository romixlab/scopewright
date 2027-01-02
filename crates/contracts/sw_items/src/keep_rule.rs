//! The keep rule of a track (REC-27): a user item of the project per track that has one, about the whole project, without
//! anchors. It is put again when the rule changes and deleted when the rule is taken off.
//!
//! The payload is a [TrackKeepRule] in `shrink_wrap` bytes: the rule alone. What was kept and what went is told by the entries of
//! each run, never here.

#[cfg(feature = "std")]
use crate::item;
use eventfull_core::TrackId;
use ww_api::prelude::*;
use ww_si::units::Byte;
use ww_si::{Count, Nanos};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TRACK_KEEP_RULE_PATH: &str = "keep_rule::TrackKeepRule";

/// Most kinds of items a rule keeps the track around.
pub const KEEP_AROUND_MAX: usize = 8;
/// Longest name of a kind of items, in bytes.
pub const KEEP_KIND_MAX: usize = 128;

/// The keep rule of a track, as the project stores it.
// spirit-level: allow(dead-pub) the wire type that defines the value; std code takes its generated TrackKeepRuleOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackKeepRule<'i> {
    /// The track, in every run recorded from then on.
    pub track: TrackId,
    /// Its newest part of this length always stays; `None` for no bound by time.
    pub age: Option<Nanos<i64>>,
    /// Its newest part of this size always stays; `None` for no bound by size.
    pub bytes: Option<Count<Byte, u64>>,
    /// Most that waits for the decoders past that part.
    pub wait_max: Count<Byte, u64>,
    /// Most that is kept around items past that part.
    pub kept_max: Count<Byte, u64>,
    /// What it is kept around; empty keeps the newest part alone.
    pub around: MaxLen<RefVec<'i, StoredKeepAround<'i>>, KEEP_AROUND_MAX>,
    /// What a decoder that hangs does.
    pub hung: StoredKeepHung,
    /// What happens once all that may be kept is.
    pub full: StoredKeepFull,
    /// A thin overview of what goes stays.
    pub overview: bool,
    /// What of the track is written to disk.
    pub disk: StoredKeepDisk,
}

/// What a track is kept around, and how much of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StoredKeepAround<'i> {
    /// The items.
    pub items: StoredKeepItems<'i>,
    /// The track of them; `None` for every track computed from the one of the rule.
    pub on: Option<TrackId>,
    /// How much before such an item stays.
    pub before: Nanos<i64>,
    /// How much after it stays.
    pub after: Nanos<i64>,
}

/// Which items a track is kept around.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum StoredKeepItems<'i> {
    /// Those that tell of trouble.
    Errors,
    /// Those of one kind, as the lane calls it.
    Kind(MaxLen<&'i str, KEEP_KIND_MAX>),
    /// The markers a person sets while it is recorded.
    Markers,
    /// Those that are not as asked, and those that tell of trouble too.
    Warnings,
}

/// What a decoder that hangs does once it holds all that may wait.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum StoredKeepHung {
    /// The oldest data goes unread, which its hole and a notice say.
    DropAndTell,
    /// The recording stops.
    StopRecording,
}

/// What happens once all that may be kept is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum StoredKeepFull {
    /// What is kept stays, and nothing more is.
    KeepFirst,
    /// The oldest goes for the newest.
    KeepNewest,
}

/// What of a track with a rule is written to disk.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum StoredKeepDisk {
    /// What is kept, while the session is recorded to disk.
    KeptWhileRecording,
    /// Nothing, which only a project in memory can do.
    Nothing,
    /// The newest part too.
    Everything,
}

#[cfg(feature = "std")]
impl TrackKeepRuleOwned {
    /// The longest of what stays before an item, 0 for a rule around none; a margin below 0 counts as none.
    pub fn before_max(&self) -> Nanos<i64> {
        let before = self.around.iter().map(|around| around.before);
        before.fold(Nanos::new(0), Nanos::max)
    }
}

/// The rule that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<TrackKeepRuleOwned> {
    item::read(TRACK_KEEP_RULE_PATH, (krate, path), value)
}

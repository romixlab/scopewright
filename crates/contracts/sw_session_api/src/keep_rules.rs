//! `session.keep_rules`: how much of a recorded track is held, and what of it is kept longer (REC-27).

use crate::SessionError;
use sw_api_types::{ActorId, EntryRef, ItemRef, RunId, SessionTime, TimeRange, TrackId};
use ww_api::prelude::*;
use ww_si::units::{Byte, Item};
use ww_si::{Count, Nanos};

/// Most tracks of a project with a rule.
pub const KEEP_RULES_MAX: usize = 32;
/// Most kinds of items a rule keeps its track around.
pub const KEEP_AROUND_MAX: usize = 8;
/// Longest name of a kind of items, in bytes.
pub const KEEP_KIND_MAX: usize = 128;
/// The longest time that stays before or after an item: an hour.
pub const KEEP_MARGIN_MAX: Nanos<i64> = Nanos::new(3_600_000_000_000);
/// Longest reason of `keep`, in bytes.
pub const KEEP_WHY_MAX: usize = 256;
/// Longest name of a reader, in bytes.
pub const KEEP_READER_MAX: usize = 256;
/// Most kept stretches of one answer.
pub const KEPT_LISTED_MAX: usize = 256;
/// Most readers of one track.
pub const KEEP_READERS_MAX: usize = 16;
/// Most that waits for the decoders past the newest part, where a rule gives nothing else: 64 MiB.
pub const KEEP_WAIT_DEFAULT: Count<Byte, u64> = Count::new(64 << 20);
/// Most that is kept around items, where a rule gives nothing else: 256 MiB.
pub const KEEP_KEPT_DEFAULT: Count<Byte, u64> = Count::new(256 << 20);

/// The keep rules of the tracks of the caller's session. A track without one is held whole, and none has one by itself.
///
/// A rule lets go of the old data of one recorded track while it is recorded: its newest part stays, for a time or a size, and
/// older data only around the items the rule names, such as the errors a decoder found. What goes is gone for good; the lane
/// shows a hole there that says so. Tracks computed from it, such as those of a decoder, stay whole.
///
/// The rule is the permission: once it is set, nobody is asked again. It covers what is recorded from then on, never what was
/// there before.
#[ww_trait(local = "KeepRules")]
pub trait KeepRulesApi {
    /// The rules there are, each with what the track holds now, what went, and which reader holds data back.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, KeepRuleInfo<'i>>, KEEP_RULES_MAX>, SessionError>;

    /// Sets the rule of `track`, in place of the one it had. From then on its old data goes for good while it is recorded: no
    /// undo brings it back, and undoing the rule only ends it. Ask the person before you set one on their recording.
    ///
    /// Refused, with the reason, for a track computed from others, for a rule without a bound, and for a size of 0. A recording
    /// that began without a rule on the track holds it whole to its end: `list` says that the rule waits for the next one.
    #[effect(destructive)]
    fn set(track: TrackId, rule: KeepRule<'i>) -> Result<(), SessionError>;

    /// Takes the rule off `track`: what it holds now and all that comes stays. Undone as any edit, which sets the rule again.
    #[effect(edit)]
    fn clear(track: TrackId) -> Result<(), SessionError>;

    /// Keeps `range` of `track` past the newest part, as a mark by hand, in the recording that runs. Answers what of it was gone
    /// already. Counts toward `kept_max` of the rule. Undone as any edit. Refused for a track without a rule at work.
    #[effect(edit)]
    fn keep(track: TrackId, range: TimeRange, why: Option<MaxLen<&str, KEEP_WHY_MAX>>) -> Result<KeptByHand, SessionError>;

    /// Keeps what just happened, as a mark by hand: of every track recorded under a rule, all that its newest part holds now. What
    /// comes next goes on as before. Answers the entries that keep it, one for the tracks of a recording: each is undone as any
    /// edit, and `let_go` takes it. Refused while no track is recorded under a rule, and while there is nothing yet.
    #[effect(edit)]
    fn keep_recent() -> Result<MaxLen<RefVec<'i, EntryRef>, KEEP_RULES_MAX>, SessionError>;

    /// The stretches of `track` kept past its newest part, in its newest recording under a rule: the oldest first, those alone that
    /// start at `from` or later when it is given. An answer of 256 may not be all: ask again from the start of the last one. What was
    /// let go is not among them.
    #[effect(read)]
    fn kept(track: TrackId, from: Option<SessionTime>) -> Result<MaxLen<RefVec<'i, KeptStretchInfo<'i>>, KEPT_LISTED_MAX>, SessionError>;

    /// Lets the kept stretch `entry` go, on every track it is of: its data goes for good as any other that is older than the newest
    /// part. An undo brings the stretch back whole only as long as the newest part is, a minute for a rule of a minute; what went
    /// by then stays gone. Ask the person before you let go of what they or a decoder kept.
    #[effect(destructive)]
    fn let_go(entry: EntryRef) -> Result<(), SessionError>;
}

/// How much of a track is held, and what of it is kept longer.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeepRule<'i> {
    /// The newest part of the track that always stays, as long as this; `None` for no bound by time.
    pub age: Option<Nanos<i64>>,
    /// The newest part that always stays, as large as this; `None` for no bound by size. With both, the one reached first
    /// counts. One of them at least.
    pub bytes: Option<Count<Byte, u64>>,
    /// Most that waits past the newest part until every decoder has read it; never 0.
    pub wait_max: Count<Byte, u64>,
    /// Most that is kept around items past the newest part; 0 keeps nothing there.
    pub kept_max: Count<Byte, u64>,
    /// What the track is kept around; empty keeps the newest part alone.
    pub around: MaxLen<RefVec<'i, KeepAround<'i>>, KEEP_AROUND_MAX>,
    /// What happens when a decoder hangs and `wait_max` is reached.
    pub hung: KeepHung,
    /// What happens when `kept_max` is reached.
    pub full: KeepFull,
    /// A thin overview of what goes stays for the lane to draw: for each stretch the count of its items, or the lowest and the
    /// highest value. It is no data: no read, decoder or export gives it, and what went reads as a hole.
    pub overview: bool,
    /// What of the track is written to disk.
    pub disk: KeepDisk,
}

/// What a track is kept around, and how much of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeepAround<'i> {
    /// Which items.
    pub items: KeepItems<'i>,
    /// The track these items are on, such as a decoder's; `None` for every track a decoder computes from this one. Markers have
    /// none.
    pub on: Option<TrackId>,
    /// How much of the track before such an item stays, an hour at most.
    pub before: Nanos<i64>,
    /// How much of it after the item stays, an hour at most, and never less than the item is long.
    pub after: Nanos<i64>,
}

/// Which items a track is kept around.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum KeepItems<'i> {
    /// Those that a decoder attached to the track marks as errors: a framing error, an address nobody answered, a value a check
    /// calls bad. Without a decoder attached nothing yields errors, and the rule keeps the newest part alone.
    Errors,
    /// Those of one kind, as a card of the lane names it, such as `0x123`, or by the name of their type, such as `I2cCall`: a
    /// trigger.
    Kind(MaxLen<&'i str, KEEP_KIND_MAX>),
    /// The markers a person or an agent sets while the track is recorded: a mark by hand.
    Markers,
    /// Those that a decoder attached to the track marks as warnings, such as a command cancelled, and errors too.
    Warnings,
}

/// What happens when a decoder hangs and all that may wait for it does.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum KeepHung {
    /// The oldest data goes before the decoder read it, which its hole and a notice say.
    DropAndTell,
    /// The recording stops.
    StopRecording,
}

/// What happens when all that may be kept is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum KeepFull {
    /// What is kept stays, and nothing more is kept.
    KeepFirst,
    /// The oldest that is kept goes for the newest.
    KeepNewest,
}

/// What of a track with a rule is written to disk.
///
/// A project in memory writes nothing by itself. One in a file writes all it records, and deletes from the disk what the rule lets
/// go of: the newest part, what waits and what is kept lie there, and no more. A file recorded under a rule opens only in a
/// Scopewright that knows of rules.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum KeepDisk {
    /// What is kept, while the session is recorded to disk. The newest part is in RAM alone, and goes to the disk once the
    /// recording is saved or closed: a crash before that loses it, and a full disk refuses it then (`Storage::unwritten`).
    KeptWhileRecording,
    /// Nothing: for a project in memory. Refused in a project that lies in a file; a rule set before it did has no effect there.
    Nothing,
    /// The newest part too.
    Everything,
}

/// The rule of a track, with what it did.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeepRuleInfo<'i> {
    /// The track.
    pub track: TrackId,
    /// Its rule.
    pub rule: KeepRule<'i>,
    /// Whether the rule lets go of data now.
    pub works: KeepWorks,
    /// The newest recording under the rule, until it is saved or closed; `None` before the first.
    pub held: Option<KeepHeld<'i>>,
}

/// Whether a rule lets go of data now.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum KeepWorks {
    /// The track is recorded and the rule is at work.
    Now,
    /// The track is not recorded now: the rule begins with its next recording.
    NextRecording,
    /// The recording that runs began without the rule and holds the track whole: the rule begins with the next one.
    AfterThisRecording,
    /// The track is held whole, as the rule cannot work in files: it wants nothing on the disk and the project lies in one, or the
    /// project moved from memory to a file while something was written: saved again once nothing is, the rule works.
    OnDisk,
}

/// What a track with a rule holds, and what went of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeepHeld<'i> {
    /// The run.
    pub run: RunId,
    /// The newest part, with what is on its way out.
    pub newest: Count<Byte, u64>,
    /// What waits for a reader past the newest part.
    pub waiting: Count<Byte, u64>,
    /// What is kept past the newest part.
    pub kept: Count<Byte, u64>,
    /// The stretches kept.
    pub stretches: Count<Item, u32>,
    /// What was recorded before the rule, which stays.
    pub before_rule: Count<Byte, u64>,
    /// What went for good.
    pub dropped: Count<Byte, u64>,
    /// Of that, what went before every reader had read it.
    pub unread: Count<Byte, u64>,
    /// The stretches that were to be kept and are not: nothing of them was left, or there was no more room.
    pub not_kept: Count<Item, u64>,
    /// The readers of the track, the one furthest behind first.
    pub readers: MaxLen<RefVec<'i, KeepReader<'i>>, KEEP_READERS_MAX>,
    /// The recording stopped, as a reader hung and the rule says to stop then.
    pub is_stopped: bool,
    /// The newest part goes to the disk as it is recorded; false while it is in RAM alone.
    pub writes_window: bool,
}

/// A reader of a track with a rule, such as a decoder: data goes only once each has read it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeepReader<'i> {
    /// Its name: `decoder-1 UART`.
    pub name: MaxLen<&'i str, KEEP_READER_MAX>,
    /// It is done with all before this time; `None` while it has read nothing.
    pub read_to: Option<SessionTime>,
    /// It is the one whose reading the data waits for.
    pub holds: bool,
    /// It failed without a word, and holds what it had not read until it is attached again.
    pub is_lost: bool,
}

/// What came of a mark by hand.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct KeptByHand {
    /// Something of it was there and is kept.
    pub is_kept: bool,
    /// The bytes of the stretches it reaches into that were gone before.
    pub gone: Count<Byte, u64>,
}

/// A stretch of a track that is kept past the newest part.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct KeptStretchInfo<'i> {
    /// The entry that keeps it, which `let_go` takes.
    pub entry: EntryRef,
    /// What of the track is kept, its margins in it. It may reach past what is recorded yet.
    pub range: TimeRange,
    /// What asked for it.
    pub by: KeptBy<'i>,
    /// Who made the entry: the app for a decoder.
    pub actor: ActorId,
    /// The item it is kept for, such as an error of a decoder.
    pub item: Option<ItemRef>,
    /// Why, for people.
    pub why: Option<MaxLen<&'i str, KEEP_WHY_MAX>>,
}

/// What asked to keep a stretch.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum KeptBy<'i> {
    /// A person or an agent, with `keep`, `keep_recent`, a marker or in the lane.
    Hand,
    /// A decoder, by its name: for what it found.
    Decoder(MaxLen<&'i str, KEEP_READER_MAX>),
    /// A trigger, by its name.
    Trigger(MaxLen<&'i str, KEEP_READER_MAX>),
    /// One of many, whose name was not kept.
    Others,
}

/// `KeepRules`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{KeepRules, KeepRulesDyn};

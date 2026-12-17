//! Comment threads as `session.threads` reads them: a first comment on its targets, its replies and its state.

use crate::{COMMENT_MAX, TAG_MAX, TAGS_MAX};
#[cfg(feature = "std")]
use sw_api_types::TargetOwned;
use sw_api_types::{ACTOR_NAME_MAX, ActorId, EntryRef, Target, ThreadState, TimeRange};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most targets of one thread: eventfull's anchors of one item.
pub const TARGETS_MAX: usize = 64;
/// Most replies one thread lists: its newest.
pub const REPLIES_MAX: usize = 32;
/// Most threads one page lists.
pub const THREADS_PAGE_MAX: usize = 50;
/// Longest text a thread query looks for, in bytes.
pub const QUERY_TEXT_MAX: usize = 256;

/// Which threads `session.threads` lists; each field set narrows the list.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct ThreadQuery<'i> {
    /// Resolved threads only, or open ones only.
    pub resolved: Option<bool>,
    /// Threads this actor started.
    pub author: Option<ActorId>,
    /// Threads with this tag.
    pub tag: Option<MaxLen<&'i str, TAG_MAX>>,
    /// Threads with a comment whose text holds this, letter case ignored.
    pub text: Option<MaxLen<&'i str, QUERY_TEXT_MAX>>,
}

/// One comment of a thread: its first or a reply.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PostInfo<'i> {
    /// Its id, which `reply`, `resolve`, `edit_comment` and `delete_items` take.
    pub id: EntryRef,
    /// The entry that last changed it: the version `edit_comment` names as read, and the entry `revert` takes.
    pub changed: EntryRef,
    /// Who wrote it.
    pub actor: ActorId,
    /// That actor's name; `None` when the project does not know it.
    pub author: Option<MaxLen<&'i str, ACTOR_NAME_MAX>>,
    /// Its text; one another program wrote is cut at [COMMENT_MAX].
    pub text: MaxLen<&'i str, COMMENT_MAX>,
    /// The thread's state it set: a resolve or a reopen.
    pub state: Option<ThreadState>,
}

/// A comment thread of the project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ThreadInfo<'i> {
    /// Its first comment; its id names the thread.
    pub root: PostInfo<'i>,
    /// Its tags.
    pub tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
    /// What it is about, in order; none for the whole session. `None` for a target this version cannot name.
    pub targets: MaxLen<RefVec<'i, Option<Target<'i>>>, TARGETS_MAX>,
    /// From the start of its first target to the end of its last on the session's timeline; `None` when none is on it.
    pub range: Option<TimeRange>,
    /// Its newest state change resolved it.
    pub resolved: bool,
    /// Its newest replies, oldest first, at most [REPLIES_MAX].
    pub replies: MaxLen<RefVec<'i, PostInfo<'i>>, REPLIES_MAX>,
    /// How many older replies are left out; `session.user_items` lists them.
    pub older: Count<Item, u32>,
}

/// One page of threads.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ThreadPage<'i> {
    /// The threads, by the id of their first comment, at most [THREADS_PAGE_MAX]; long texts end a page early.
    pub threads: MaxLen<RefVec<'i, ThreadInfo<'i>>, THREADS_PAGE_MAX>,
    /// The cursor of the next page; `None` after the last.
    pub next: Option<EntryRef>,
}

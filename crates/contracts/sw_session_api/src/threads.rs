//! `session.threads`: the comment threads and markers of the caller's session, and the threads `list` reads: a first
//! comment on its targets, its replies and its state.

use crate::{COMMENT_MAX, ENTRIES_MAX, SessionError, TAG_MAX, TAGS_MAX, UserItemPage};
#[cfg(feature = "std")]
use sw_api_types::TargetOwned;
use sw_api_types::{ACTOR_NAME_MAX, ActorId, EntryRef, MarkerKind, Target, ThreadState, TimeRange};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most targets of one thread: eventfull's anchors of one item.
pub const TARGETS_MAX: usize = 64;
/// Most replies one thread lists: its newest.
pub const REPLIES_MAX: usize = 32;
/// Most threads one page lists.
pub const THREADS_PAGE_MAX: usize = 50;
/// Longest text a thread query looks for, in bytes.
pub const QUERY_TEXT_MAX: usize = 256;

/// Which threads `session.threads.list` lists; each field set narrows the list.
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
    /// How many older replies are left out; `session.threads.user_items` lists them.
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

/// The comment threads and user items of the caller's session.
#[ww_trait(local = "Threads")]
pub trait ThreadsApi {
    /// The comment threads of the project that `query` names, of every actor, by the id of their first comment. The
    /// page starts after the thread `after` and holds at most `limit`.
    #[effect(read)]
    fn list(query: ThreadQuery<'i>, after: Option<EntryRef>, limit: u16) -> Result<ThreadPage<'i>, SessionError>;

    /// The comments and markers of the project, of every actor, ordered by id. The page starts after the item `after`
    /// and holds at most `limit`.
    #[effect(read)]
    fn user_items(after: Option<EntryRef>, limit: u16) -> Result<UserItemPage<'i>, SessionError>;

    /// Starts a comment thread on `targets` and returns its id; no target: about the whole session. On a comment
    /// alone it is a reply to that comment's thread, which has no tags. In a comparison, a comment on tracks of one
    /// compared project alone goes into that project.
    #[effect(edit)]
    fn comment(
        targets: MaxLen<RefVec<'i, Target<'i>>, TARGETS_MAX>,
        text: MaxLen<&'i str, COMMENT_MAX>,
        tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
    ) -> Result<EntryRef, SessionError>;

    /// Replies to the thread of the comment `thread` and returns the reply's id. With `state` it resolves or reopens
    /// the thread too, and the text may be blank.
    #[effect(edit)]
    fn reply(thread: EntryRef, text: MaxLen<&'i str, COMMENT_MAX>, state: Option<ThreadState>) -> Result<EntryRef, SessionError>;

    /// Resolves the thread of the comment `thread`, or with `resolved` false opens it again: a reply without text.
    #[effect(edit)]
    fn resolve(thread: EntryRef, resolved: bool) -> Result<EntryRef, SessionError>;

    /// Changes a comment's text and tags; a reply has no tags. With `read_at`, the version read (its `changed`), a
    /// change since refuses with `Conflict`.
    #[effect(edit)]
    fn edit(
        post: EntryRef,
        read_at: Option<EntryRef>,
        text: MaxLen<&'i str, COMMENT_MAX>,
        tags: MaxLen<RefVec<'i, MaxLen<&'i str, TAG_MAX>>, TAGS_MAX>,
    ) -> Result<(), SessionError>;

    /// Adds `targets` to the thread of the comment `thread`, those it is not on yet. `read_at` as for `edit_comment`.
    #[effect(edit)]
    fn add_targets(
        thread: EntryRef,
        read_at: Option<EntryRef>,
        targets: MaxLen<RefVec<'i, Target<'i>>, TARGETS_MAX>,
    ) -> Result<(), SessionError>;

    /// Takes the target at `index` of the thread's `targets` off the thread of the comment `thread`. `read_at` as for
    /// `edit_comment`.
    #[effect(edit)]
    fn remove_target(thread: EntryRef, read_at: Option<EntryRef>, index: Index<Item, u8>) -> Result<(), SessionError>;

    /// Changes the text of comments and the name of markers, of any actor: all of them, or none.
    #[effect(edit)]
    fn edit_items(entries: MaxLen<RefVec<'i, EntryRef>, ENTRIES_MAX>, text: MaxLen<&'i str, COMMENT_MAX>) -> Result<(), SessionError>;

    /// Deletes comments, with their replies, and markers, of any actor: all of them, or none.
    #[effect(edit)]
    fn delete_items(entries: MaxLen<RefVec<'i, EntryRef>, ENTRIES_MAX>) -> Result<(), SessionError>;

    /// Changes the kind of the marker `marker`, of any actor. `UnknownEntry` for a comment.
    #[effect(edit)]
    fn set_marker_kind(marker: EntryRef, kind: MarkerKind) -> Result<(), SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Threads, ThreadsDyn};

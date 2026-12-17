//! The posts of a comment thread after its first (MRK-5): replies, a resolve or a reopen, a comment's new text, and
//! the thread's targets.

use super::note::Note;
use super::{ItemError, Placed, ThreadError, edit_call, new_item, noted, placed};
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{ANCHORS_MAX, CommentOwned, ItemEditOwned, ProjectModel, ThreadState, UserItemOwned};
use sw_api_types::{EntryRef, LookupError, TargetOwned};
use ww_si::Index;
use ww_si::units::Item;

use super::Editor;

impl Tapes {
    /// Puts a reply of `by` to the thread of the comment `thread`; with `state` it resolves or reopens the thread.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `thread` is no comment of the project.
    pub fn reply(&mut self, by: Editor<'_>, thread: EntryRef, text: &str, state: Option<ThreadState>) -> Result<Placed, ItemError> {
        let payload = Note::Comment(CommentOwned { text: text.to_owned(), tags: Vec::new(), state }).payload()?;
        let entry = self.edit(by, |model, at| {
            let root = thread_root(model, thread)?;
            new_item(at, Vec::new(), Some(root.id), payload)
        })?;
        placed(entry)
    }

    /// Gives the comment `post` the text `text` and the tags `tags`. With `read_at`, the version read, a change since
    /// refuses.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `post` is no comment of the project, [ItemError::Thread(ThreadError::Conflict)] for a change since
    /// `read_at`, [ItemError::Thread(ThreadError::TagsOnReply)] for tags on a reply.
    pub fn edit_comment(
        &mut self,
        by: Editor<'_>,
        post: EntryRef,
        read_at: Option<EntryRef>,
        text: &str,
        tags: Vec<String>,
    ) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _| {
            let (item, Note::Comment(comment)) = noted(model, post)? else {
                return Err(ItemError::Lookup(LookupError::UnknownEntry));
            };
            unchanged(model, post, read_at)?;
            if item.parent.is_some() && !tags.is_empty() {
                return Err(ItemError::Thread(ThreadError::TagsOnReply));
            }
            let comment = CommentOwned { text: text.to_owned(), tags, state: comment.state };
            let item = UserItemOwned { payload: Note::Comment(comment).payload()?, ..item.clone() };
            edit_call(vec![ItemEditOwned::Put(item)])
        })
    }

    /// Adds `targets` to the thread of the comment `thread`, those it is not on yet. With `read_at`, the version of
    /// the thread's first comment read, a change since refuses.
    ///
    /// # Errors
    ///
    /// [ItemError::Thread(ThreadError::Unchanged)] when the thread is on all of them already, [ItemError::Thread(ThreadError::TooManyTargets)] past
    /// [ANCHORS_MAX], and as [Tapes::comment] and [Tapes::edit_comment] do.
    pub fn add_targets(
        &mut self,
        by: Editor<'_>,
        thread: EntryRef,
        read_at: Option<EntryRef>,
        targets: &[TargetOwned],
    ) -> Result<EntryRef, ItemError> {
        let spots = targets.iter().map(|target| self.spot(target, by.now)).collect::<Result<Vec<_>, _>>()?;
        let clock = self.captures().session().key();
        self.edit(by, |model, _| {
            let root = thread_root(model, thread)?;
            unchanged(model, root.id, read_at)?;
            let mut anchors = root.anchors.clone();
            for spot in &spots {
                let anchor = spot.anchor(model, (by.now, clock))?;
                if !anchors.contains(&anchor) {
                    anchors.push(anchor);
                }
            }
            if anchors.len() == root.anchors.len() {
                return Err(ItemError::Thread(ThreadError::Unchanged));
            }
            if anchors.len() > ANCHORS_MAX {
                return Err(ItemError::Thread(ThreadError::TooManyTargets));
            }
            edit_call(vec![ItemEditOwned::Put(UserItemOwned { anchors, ..root.clone() })])
        })
    }

    /// Takes the target at `index` off the thread of the comment `thread`. `read_at` as for [Tapes::add_targets].
    ///
    /// # Errors
    ///
    /// [ItemError::Thread(ThreadError::NoTarget)] when the thread has no target at `index`, and as [Tapes::edit_comment] does.
    pub fn remove_target(
        &mut self,
        by: Editor<'_>,
        thread: EntryRef,
        read_at: Option<EntryRef>,
        index: Index<Item, u8>,
    ) -> Result<EntryRef, ItemError> {
        let index = usize::from(index.get());
        self.edit(by, |model, _| {
            let root = thread_root(model, thread)?;
            unchanged(model, root.id, read_at)?;
            if index >= root.anchors.len() {
                return Err(ItemError::Thread(ThreadError::NoTarget));
            }
            let mut anchors = root.anchors.clone();
            anchors.remove(index);
            edit_call(vec![ItemEditOwned::Put(UserItemOwned { anchors, ..root.clone() })])
        })
    }
}

/// The first comment of the thread of comment `post`.
fn thread_root(model: &ProjectModel, post: EntryRef) -> Result<&UserItemOwned, ItemError> {
    let (item, Note::Comment(_)) = noted(model, post)? else {
        return Err(ItemError::Lookup(LookupError::UnknownEntry));
    };
    match item.parent {
        None => Ok(item),
        Some(root) => model.state.items.get(&root).ok_or(ItemError::Lookup(LookupError::UnknownEntry)),
    }
}

/// Refuses when item `id` changed since the version `read_at`.
fn unchanged(model: &ProjectModel, id: EntryRef, read_at: Option<EntryRef>) -> Result<(), ItemError> {
    match read_at {
        Some(read) if model.item_version(id) != Some(read) => Err(ItemError::Thread(ThreadError::Conflict)),
        _ => Ok(()),
    }
}

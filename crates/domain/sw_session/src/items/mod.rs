//! The comments and markers of a session, user items of its project (PLAT-8): eventfull's own `Comment` and `Marker`,
//! put, changed and deleted as entries of the project track, each by its actor. Each entry is undone by its actor and
//! reverted by anyone.
//!
//! An entry is in the project file at once. The session keeps which entries no save has sealed yet, to say that it
//! has unsaved changes ([Tapes::unstored]) and to take them back when they are discarded ([Tapes::take_back]).

mod error;
mod note;
mod place;
mod posts;
mod read;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thread_tests;
mod threads;

pub use error::{ArgumentError, ItemError, TakeBackError, ThreadError};

use crate::tapes::Tapes;
use crate::who::Doer;
use note::Note;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{
    ANCHORS_MAX, AnchorOwned, CallOwned, CommentOwned, DeleteItem, EditItemsOwned, ItemEditOwned, MarkerKind, MarkerOwned, NewItemOwned,
    ProjectModel, ProjectRef, PutItemsOwned, Revert, TypedItemOwned, UserItemOwned,
};
use sw_api_types::{ActorId, EntryRef, LookupError, SessionTime, TargetOwned};
use sw_capture::Actor;

/// Who edits the project, and when.
#[derive(Clone, Copy, Debug)]
pub struct Editor<'a> {
    /// The actor of the entry.
    pub actor: ActorId,
    /// Its name and kind, which the project keeps with the entry.
    pub doer: Doer<'a>,
    /// The session's time, the end so far of a tape still written.
    pub now: SessionTime,
}

/// A user item put: its id, and the entry that put it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The item, which edits, deletes and targets name.
    pub item: EntryRef,
    /// The entry of the project track, which a revert names.
    pub entry: EntryRef,
}

/// The project entries of actors that no save has sealed yet: the first of them and the last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unsaved {
    first: ProjectRef,
    last: ProjectRef,
}

impl Tapes {
    /// Starts a comment thread of `by` on `targets`; none: about the whole session. On a comment alone it is a reply
    /// to that comment's thread, and has no tags.
    ///
    /// # Errors
    ///
    /// [ItemError] when a target names nothing, tags come with a reply, or the project refuses the comment.
    pub fn comment(&mut self, by: Editor<'_>, targets: &[TargetOwned], text: &str, tags: Vec<String>) -> Result<Placed, ItemError> {
        if targets.len() > ANCHORS_MAX {
            return Err(ItemError::Thread(ThreadError::TooManyTargets));
        }
        let comment = CommentOwned { text: text.to_owned(), tags, state: None };
        self.put(by, targets, &Note::Comment(comment))
    }

    /// Puts a marker of `by` named `name` on `target`.
    ///
    /// # Errors
    ///
    /// [ItemError] when the target names nothing or the project refuses the marker.
    pub fn mark(&mut self, by: Editor<'_>, target: &TargetOwned, name: &str, kind: MarkerKind) -> Result<Placed, ItemError> {
        let marker = MarkerOwned { name: name.to_owned(), colour: None, note: String::new(), kind };
        self.put(by, core::slice::from_ref(target), &Note::Marker(marker))
    }

    /// Gives the comments and markers `items` the text `text`: a comment's text, a marker's name. All of them in one
    /// entry, or none.
    ///
    /// # Errors
    ///
    /// [ArgumentError::NoItems] for an empty list. [ItemError::Lookup] for an item that is no comment or marker of the
    /// project. [ArgumentError::NameTooLong] when a marker's name cannot hold the text.
    pub fn edit_items(&mut self, by: Editor<'_>, items: &[EntryRef], text: &str) -> Result<EntryRef, ItemError> {
        let items: BTreeSet<EntryRef> = items.iter().copied().collect();
        self.edit(by, |model, _| {
            let edits: Result<Vec<_>, ItemError> = items
                .iter()
                .map(|id| {
                    let (item, mut note) = noted(model, *id)?;
                    note.set_text(text)?;
                    Ok(ItemEditOwned::Put(UserItemOwned { payload: note.payload()?, ..item.clone() }))
                })
                .collect();
            edit_call(edits?)
        })
    }

    /// Deletes the comments and markers `items`, a comment with its replies. All of them in one entry, or none.
    ///
    /// # Errors
    ///
    /// [ArgumentError::NoItems] for an empty list. [ItemError::Lookup] for an item that is no comment or marker of the
    /// project.
    pub fn delete_items(&mut self, by: Editor<'_>, items: &[EntryRef]) -> Result<EntryRef, ItemError> {
        let items: BTreeSet<EntryRef> = items.iter().copied().collect();
        self.edit(by, |model, _| {
            let mut edits = Vec::new();
            for id in &items {
                let (item, _) = noted(model, *id)?;
                // a reply goes with its thread
                if item.parent.is_none_or(|parent| !items.contains(&parent)) {
                    edits.push(ItemEditOwned::Delete(DeleteItem { id: *id }));
                }
            }
            edit_call(edits)
        })
    }

    /// Takes back the last edit of `by` still in force.
    ///
    /// # Errors
    ///
    /// [ItemError::TakeBack(TakeBackError::Nothing)] when there is none. [ItemError::TakeBack(TakeBackError::ChangedSince)] when another actor changed the same
    /// items since.
    pub fn undo(&mut self, by: Editor<'_>) -> Result<EntryRef, ItemError> {
        self.step(by, ProjectModel::undo_next)
    }

    /// Takes back the last undo of `by`, when it made no edit since.
    ///
    /// # Errors
    ///
    /// [ItemError::TakeBack(TakeBackError::Nothing)] when there is none. [ItemError::TakeBack(TakeBackError::ChangedSince)] when another actor changed the same
    /// items since.
    pub fn redo(&mut self, by: Editor<'_>) -> Result<EntryRef, ItemError> {
        self.step(by, ProjectModel::redo_next)
    }

    /// Writes the entry `next` gives of the project and `by`'s actor, an undo or a redo of `by`.
    fn step(&mut self, by: Editor<'_>, next: fn(&ProjectModel, ActorId) -> Option<CallOwned>) -> Result<EntryRef, ItemError> {
        let entry = self.edit(by, |model, _| next(model, by.actor).ok_or(ItemError::TakeBack(TakeBackError::Nothing)))?;
        self.resync();
        Ok(entry)
    }

    /// Takes back the entry `entry` of any actor. The id of a comment or marker stands for the entry that last
    /// changed it or took it away.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] for no entry of an actor: the app's own, as a tape's item, are not reverted.
    /// [ItemError::TakeBack(TakeBackError::ChangedSince)] when a later entry changed the same items, [ItemError::TakeBack(TakeBackError::NotInForce)] when the entry
    /// is taken back already.
    pub fn revert(&mut self, by: Editor<'_>, entry: EntryRef) -> Result<EntryRef, ItemError> {
        let app = self.captures().actor().id;
        let entry = self.edit(by, |model, _| {
            let of = model.item_version(entry).or_else(|| model.item_gone_by(entry)).unwrap_or(entry);
            if model.actor_of(of).is_none_or(|actor| actor == app) {
                return Err(ItemError::Lookup(LookupError::UnknownEntry));
            }
            Ok(CallOwned::Revert(Revert { of }))
        })?;
        self.resync();
        Ok(entry)
    }

    /// Takes back every entry of an actor made since the last save, newest first, as entries of the app.
    ///
    /// # Errors
    ///
    /// [ItemError] when the project refuses; the entries not taken back yet stay unsaved.
    pub fn take_back(&mut self) -> Result<(), ItemError> {
        let Some(Unsaved { first, last }) = self.unsaved else {
            return Ok(());
        };
        let app = self.captures().actor();
        for ordinal in (first.ordinal..=last.ordinal).rev() {
            let of = EntryRef::Project(ProjectRef { ordinal, ..first });
            let made = self.captures().store().call_made_as(app, |model, _| {
                let edit = model.in_force(of) && model.actor_of(of).is_some_and(|actor| actor != app.id);
                edit.then_some(CallOwned::Revert(Revert { of }))
                    .ok_or(ItemError::TakeBack(TakeBackError::NotInForce))
            });
            match made.map_err(ItemError::from) {
                // the app's own entries, and those an undo took back, stay as they are
                Ok(_) | Err(ItemError::TakeBack(TakeBackError::NotInForce)) => {}
                Err(error) => {
                    self.resync();
                    return Err(error);
                }
            }
        }
        self.unsaved = None;
        self.resync();
        Ok(())
    }

    /// Whether the project holds a comment or a marker.
    pub fn has_items(&self) -> bool {
        self.captures()
            .store()
            .project()
            .user_items()
            .iter()
            .any(|(item, _)| Note::of(&item.payload).is_some())
    }

    /// Puts `note` on `targets` as a new item.
    fn put(&mut self, by: Editor<'_>, targets: &[TargetOwned], note: &Note) -> Result<Placed, ItemError> {
        let payload = note.payload()?;
        let spots = targets.iter().map(|target| self.spot(target, by.now)).collect::<Result<Vec<_>, _>>()?;
        let clock = self.captures().session().key();
        let entry = self.edit(by, |model, at| {
            let (anchors, parent) = place::anchored(model, &spots, note, (by.now, clock))?;
            new_item(at, anchors, parent, payload)
        })?;
        placed(entry)
    }

    /// Makes the call `make` gives as an entry of `by`, the actor named in the project first. The session has
    /// unsaved changes then.
    pub(crate) fn edit(
        &mut self,
        by: Editor<'_>,
        make: impl FnOnce(&ProjectModel, EntryRef) -> Result<CallOwned, ItemError>,
    ) -> Result<EntryRef, ItemError> {
        self.name_actor(by.actor, by.doer);
        let actor = Actor { id: by.actor, ..self.captures().actor() };
        let entry = self.captures().store().call_made_as(actor, make)?;
        if let EntryRef::Project(last) = entry {
            let first = self.unsaved.map_or(last, |unsaved| unsaved.first);
            self.unsaved = Some(Unsaved { first, last });
        }
        Ok(entry)
    }
}

/// The comment or marker `id` of the project, and what it says.
fn noted(model: &ProjectModel, id: EntryRef) -> Result<(&UserItemOwned, Note), ItemError> {
    let item = model.state.items.get(&id);
    let found = item.and_then(|item| Some((item, Note::of(&item.payload)?)));
    found.ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

/// The entry `at` that puts the one item `payload` on `anchors`, a reply to `parent`.
fn new_item(at: EntryRef, anchors: Vec<AnchorOwned>, parent: Option<EntryRef>, payload: TypedItemOwned) -> Result<CallOwned, ItemError> {
    let id = at.item_id(0).ok_or(ItemError::ItemIds)?;
    let item = UserItemOwned { id, anchors, parent, payload, based_on: None };
    Ok(CallOwned::PutItems(PutItemsOwned { items: vec![NewItemOwned { item, credit: None }] }))
}

/// The item the entry `entry` of [new_item] put.
fn placed(entry: EntryRef) -> Result<Placed, ItemError> {
    let item = entry.item_id(0).ok_or(ItemError::ItemIds)?;
    Ok(Placed { item, entry })
}

/// The one entry that makes `edits`.
fn edit_call(edits: Vec<ItemEditOwned>) -> Result<CallOwned, ItemError> {
    if edits.is_empty() {
        return Err(ItemError::Argument(ArgumentError::NoItems));
    }
    Ok(CallOwned::EditItems(EditItemsOwned { edits }))
}

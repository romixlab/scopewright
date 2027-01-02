//! The comments and markers of a session, user items of its project (PLAT-8): eventfull's own `Comment` and `Marker`,
//! put, changed and deleted as entries of the project track, each by its actor. Each entry is undone by its actor and
//! reverted by anyone.
//!
//! An entry is in the project file at once. The session keeps which entries no save has sealed yet, to say that it
//! has unsaved changes ([Tapes::unstored]) and to take them back when they are discarded ([Tapes::take_back]).

mod entries;
mod error;
mod go_to;
mod marks;
mod note;
mod place;
mod posts;
mod read;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thread_tests;
mod threads;

pub use entries::{EntryEdit, EntryShown};
pub use error::{ArgumentError, ItemError, TakeBackError, ThreadError};
pub use go_to::Gone;
pub use marks::{MarkSpot, MarkerShown, markers};

use crate::tapes::Tapes;
use crate::unsaved::Unsaved;
use crate::who::Doer;
use note::Note;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{
    ANCHORS_MAX, AnchorOwned, BlobRef, CallOwned, ClockRef, CommentOwned, DeleteItem, EditItemsOwned, ItemEditOwned, MarkerKind,
    MarkerOwned, NewItemOwned, PathEditOwned, ProjectModel, ProjectRef, PutItemsOwned, Revert, TypedItemOwned, UndoKinds, UndoStep,
    UserItemOwned,
};
use sw_api_types::{ActorId, EntryRef, LookupError, SessionTime, TargetOwned};
use sw_capture::Actor;
use sw_capture::eventfull_store::StoreError;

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

/// What a comment has with it as a child of its own: the outline of a shape, what an area was drawn on. It is deleted,
/// undone and copied with the comment.
#[derive(Clone, Debug, PartialEq)]
pub struct Child {
    /// Where it sits; `None` for one about the comment as a whole.
    pub on: Option<TargetOwned>,
    /// The item.
    pub payload: TypedItemOwned,
    /// The bytes it names, put into the store before.
    pub attachments: Vec<BlobRef>,
}

/// `by` as the store is asked for its next step: the choice goes by the id alone.
fn asking(by: Editor<'_>) -> Actor {
    Actor { id: by.actor, session: 0 }
}

impl Tapes {
    /// Starts a comment thread of `by` on `targets`; none: about the whole session. On a comment alone it is a reply
    /// to that comment's thread, and has no tags.
    ///
    /// # Errors
    ///
    /// [ItemError] when a target names nothing, tags come with a reply, or the project refuses the comment.
    pub fn comment(&mut self, by: Editor<'_>, targets: &[TargetOwned], text: &str, tags: Vec<String>) -> Result<Placed, ItemError> {
        let comment = CommentOwned { text: text.to_owned(), tags, state: None };
        self.comment_with(by, targets, comment, &[])
    }

    /// [Self::comment] with `children`, all of them in the comment's entry: one undo takes them away together.
    ///
    /// # Errors
    ///
    /// As [Self::comment], also for what a child sits on.
    pub fn comment_with(
        &mut self,
        by: Editor<'_>,
        targets: &[TargetOwned],
        comment: CommentOwned,
        children: &[Child],
    ) -> Result<Placed, ItemError> {
        if targets.len() > ANCHORS_MAX {
            return Err(ItemError::Thread(ThreadError::TooManyTargets));
        }
        let note = Note::Comment(comment);
        let payload = note.payload()?;
        let spots = targets.iter().map(|target| self.spot(target, by.now)).collect::<Result<Vec<_>, _>>()?;
        let on = |child: &Child| child.on.as_ref().map(|target| self.spot(target, by.now)).transpose();
        let seats = children.iter().map(on).collect::<Result<Vec<_>, _>>()?;
        let clock = self.captures().saved_clock();
        let entry = self.edit(by, |model, at| {
            let (anchors, parent) = place::anchored(model, &spots, &note, (by.now, clock))?;
            let root = user_item((at, 0), anchors, parent, payload)?;
            let id = root.id;
            let seated = children.iter().zip(&seats);
            let under = under(model, (at, id), seated, (by.now, clock))?;
            let items = core::iter::once(root).chain(under).collect();
            Ok(put_call(items))
        })?;
        placed(entry)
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

    /// Makes the marker `marker` one of `kind`; its name, place and author stay.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] for an item that is no marker of the project.
    pub fn set_marker_kind(&mut self, by: Editor<'_>, marker: EntryRef, kind: MarkerKind) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _| {
            let (item, mut note) = noted(model, marker)?;
            note.set_kind(kind)?;
            edit_call(vec![ItemEditOwned::Put(UserItemOwned { payload: note.payload()?, ..item.clone() })])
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
    /// As [Self::undo_over].
    pub fn undo(&mut self, by: Editor<'_>) -> Result<EntryRef, ItemError> {
        self.undo_over(by, UndoKinds::NONE)
    }

    /// Takes back the last edit of `by` still in force that is not of the kinds in `over` alone. Those stepped over stay as
    /// they are.
    ///
    /// # Errors
    ///
    /// [ItemError::TakeBack] with [TakeBackError::Nothing] when there is none, and with [TakeBackError::ChangedSince] when a
    /// later entry changed the same: another actor's, or one stepped over.
    pub fn undo_over(&mut self, by: Editor<'_>, over: UndoKinds) -> Result<EntryRef, ItemError> {
        // a project just opened reads its older entries once the store is asked for them, and the model alone does not ask
        drop(self.captures().store().undo_next_by(asking(by), over));
        self.step(by, |model| model.undo_step(by.actor, over))
    }

    /// Takes back the last undo of `by`, when it made no edit since.
    ///
    /// # Errors
    ///
    /// As [Self::undo_over].
    pub fn redo(&mut self, by: Editor<'_>) -> Result<EntryRef, ItemError> {
        self.redo_over(by, UndoKinds::NONE)
    }

    /// Takes back the last undo of `by` that is not of the kinds in `over` alone, when it made no other edit since.
    ///
    /// # Errors
    ///
    /// As [Self::undo_over].
    pub fn redo_over(&mut self, by: Editor<'_>, over: UndoKinds) -> Result<EntryRef, ItemError> {
        // as for an undo
        drop(self.captures().store().redo_next_by(asking(by), over));
        self.step(by, |model| model.redo_step(by.actor, over))
    }

    /// Writes the entry `next` gives of the project, an undo or a redo of `by`.
    fn step(&mut self, by: Editor<'_>, next: impl FnOnce(&ProjectModel) -> Option<UndoStep>) -> Result<EntryRef, ItemError> {
        let nothing = ItemError::TakeBack(TakeBackError::Nothing);
        let entry = self.edit(by, |model, _| next(model).map(|step| step.call).ok_or(nothing))?;
        self.resync();
        Ok(entry)
    }

    /// Takes back the entry `entry` of any actor. The id of a comment or marker stands for the entry that last
    /// changed it or took it away.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] for no entry of an actor: the app's own, as a tape's item, are not reverted.
    /// [ItemError::TakeBack] with [TakeBackError::ChangedSince] when a later entry changed the same items, [ItemError::TakeBack(TakeBackError::NotInForce)] when the entry
    /// is taken back already.
    pub fn revert(&mut self, by: Editor<'_>, entry: EntryRef) -> Result<EntryRef, ItemError> {
        let app = self.captures().actor().id;
        // as for an undo
        drop(self.captures().store().project().call_of(entry));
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

    /// Puts `note` on `targets` as a new item.
    fn put(&mut self, by: Editor<'_>, targets: &[TargetOwned], note: &Note) -> Result<Placed, ItemError> {
        let payload = note.payload()?;
        let spots = targets.iter().map(|target| self.spot(target, by.now)).collect::<Result<Vec<_>, _>>()?;
        let clock = self.captures().saved_clock();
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
        let actor = self.writes_as(by);
        let entry = self.captures().store().call_made_as(actor, make)?;
        if let EntryRef::Project(entry) = entry {
            self.note_unsaved(entry);
        }
        Ok(entry)
    }

    /// The actor that `by` writes the store as, named in the project first: for runs and paths written beside the tapes.
    /// Tell of its entries with [note_unsaved](Self::note_unsaved).
    pub fn writes_as(&mut self, by: Editor<'_>) -> Actor {
        self.name_actor(by.actor, by.doer);
        Actor { id: by.actor, ..self.captures().actor() }
    }

    /// Makes `edits` of the project's paths as one entry of `by`, which one undo of theirs takes back. The session has unsaved
    /// changes then.
    ///
    /// # Errors
    ///
    /// What the store refused, as a path that changed since the edit was made.
    pub fn edit_paths(&mut self, by: Editor<'_>, edits: Vec<PathEditOwned>) -> Result<EntryRef, StoreError> {
        let actor = self.writes_as(by);
        let entry = self.captures().store().edit_paths_as(actor, edits)?;
        if let EntryRef::Project(entry) = entry {
            self.note_unsaved(entry);
        }
        Ok(entry)
    }

    /// Counts `entry`, an actor's, among the unsaved changes.
    pub fn note_unsaved(&mut self, entry: ProjectRef) {
        let (first, last) = self.unsaved.map_or((entry, entry), |unsaved| (unsaved.first, unsaved.last));
        let last = if entry.ordinal > last.ordinal { entry } else { last };
        self.unsaved = Some(Unsaved { first, last });
    }
}

/// Whether `payload` is a comment or a marker.
pub(crate) fn is_note(payload: &TypedItemOwned) -> bool {
    Note::of(payload).is_some()
}

/// The comment or marker `id` of the project, and what it says.
fn noted(model: &ProjectModel, id: EntryRef) -> Result<(&UserItemOwned, Note), ItemError> {
    let item = model.state.items.get(&id);
    let found = item.and_then(|item| Some((item, Note::of(&item.payload)?)));
    found.ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

/// The entry `at` that puts the one item `payload` on `anchors`, a reply to `parent`.
pub(crate) fn new_item(
    at: EntryRef,
    anchors: Vec<AnchorOwned>,
    parent: Option<EntryRef>,
    payload: TypedItemOwned,
) -> Result<CallOwned, ItemError> {
    Ok(put_call(vec![user_item((at, 0), anchors, parent, payload)?]))
}

/// The items of the `seated` children of the item `parent`, in the entry `at` after it.
fn under<'a>(
    model: &ProjectModel,
    (at, parent): (EntryRef, EntryRef),
    seated: impl Iterator<Item = (&'a Child, &'a Option<place::Spot>)>,
    now: (SessionTime, ClockRef),
) -> Result<Vec<UserItemOwned>, ItemError> {
    let item = |(k, (child, seat)): (usize, (&Child, &Option<place::Spot>))| {
        let anchor = seat.as_ref().map(|seat| seat.anchor(model, now)).transpose()?;
        let item = user_item((at, k + 1), anchor.into_iter().collect(), Some(parent), child.payload.clone())?;
        Ok(UserItemOwned { attachments: child.attachments.clone(), ..item })
    };
    seated.enumerate().map(item).collect()
}

/// The item `payload` on `anchors`, a child of `parent`, as number `k` of those the entry `at` puts.
fn user_item(
    (at, k): (EntryRef, usize),
    anchors: Vec<AnchorOwned>,
    parent: Option<EntryRef>,
    payload: TypedItemOwned,
) -> Result<UserItemOwned, ItemError> {
    Ok(UserItemOwned {
        id: at.item_id(k).ok_or(ItemError::ItemIds)?,
        anchors,
        parent,
        payload,
        based_on: None,
        attachments: Vec::new(),
    })
}

/// The one entry that puts `items`.
fn put_call(items: Vec<UserItemOwned>) -> CallOwned {
    let items = items.into_iter().map(|item| NewItemOwned { item, credit: None }).collect();
    CallOwned::PutItems(PutItemsOwned { items })
}

/// The item the entry `entry` of [new_item] put.
fn placed(entry: EntryRef) -> Result<Placed, ItemError> {
    let item = entry.item_id(0).ok_or(ItemError::ItemIds)?;
    Ok(Placed { item, entry })
}

/// The one entry that makes `edits`.
pub(crate) fn edit_call(edits: Vec<ItemEditOwned>) -> Result<CallOwned, ItemError> {
    if edits.is_empty() {
        return Err(ItemError::Argument(ArgumentError::NoItems));
    }
    Ok(CallOwned::EditItems(EditItemsOwned { edits }))
}

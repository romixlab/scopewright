//! Several undos or redos of one actor in a row, up to a step of the project's history (DATA-12).

use super::{Editor, ItemError, TakeBackError, asking};
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{CallOwned, ProjectModel, Undo, UndoKinds};
use sw_api_types::{ActorId, EntryRef};

/// What [Tapes::go_to] came to.
#[derive(Debug)]
pub struct Gone {
    /// The undos or redos it made, the first first; never empty.
    pub entries: Vec<EntryRef>,
    /// Why it stopped before the step; `None` when it came there.
    pub stopped: Option<ItemError>,
}

/// Which way a step lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// It is in force: what came later is undone.
    Back,
    /// It is undone: redos lead up to it.
    Forward,
}

impl Tapes {
    /// Undoes the changes of `by` made after its change `to`, or does again those undone up to it. `None` undoes all of them.
    /// Changes of the kinds in `over` alone stay, as for [Self::undo_over].
    ///
    /// It makes one entry for each, so undo and redo go on from there as if the person had pressed the keys.
    ///
    /// # Errors
    ///
    /// As [Self::undo_over] when not even the first could be made; nothing changed then. [TakeBackError::Nothing] also when the
    /// project is at the step already.
    pub fn go_to(&mut self, by: Editor<'_>, over: UndoKinds, to: Option<EntryRef>) -> Result<Gone, ItemError> {
        // as for an undo
        drop(self.captures().store().undo_next_by(asking(by), over));
        let is_undone = to.is_some_and(|to| !self.is_in_force(by, to));
        let way = if is_undone { Way::Forward } else { Way::Back };
        let mut entries = Vec::new();
        // each undo leaves one change less in force, and each redo one undo less
        let end = loop {
            let mut is_there = false;
            let made = self.edit(by, |model, _| {
                is_there = is_at(model, (by.actor, over), (way, to));
                let next = match way {
                    _ if is_there => None,
                    Way::Back => model.undo_step(by.actor, over),
                    Way::Forward => model.redo_step(by.actor, over),
                };
                next.map(|step| step.call).ok_or(ItemError::TakeBack(TakeBackError::Nothing))
            });
            match made {
                Ok(entry) => entries.push(entry),
                Err(_) if is_there => break None,
                Err(error) => break Some(error),
            }
        };
        if entries.is_empty() {
            return Err(end.unwrap_or(ItemError::TakeBack(TakeBackError::Nothing)));
        }
        self.resync();
        Ok(Gone { entries, stopped: end })
    }

    /// Whether the entry `at` is in force.
    fn is_in_force(&self, by: Editor<'_>, at: EntryRef) -> bool {
        let mut is_in_force = false;
        // the model is read as a call is made, and no call is
        let made = self.captures().store().call_made_as(asking(by), |model, _| {
            is_in_force = model.in_force(at);
            Err::<CallOwned, _>(ItemError::TakeBack(TakeBackError::Nothing))
        });
        drop(made);
        is_in_force
    }
}

/// Whether nothing is left to do on the way to `to`.
fn is_at(model: &ProjectModel, (actor, over): (ActorId, UndoKinds), (way, to): (Way, Option<EntryRef>)) -> bool {
    match (way, to) {
        (Way::Forward, Some(to)) => model.in_force(to),
        // the next undo takes `to` itself, or steps over it: what came later is undone
        (Way::Back, Some(to)) => model.undo_step(actor, over).is_none_or(|step| {
            let is_next = matches!(step.call, CallOwned::Undo(Undo { of }) if of == to);
            is_next || step.stepped_over.contains(&to)
        }),
        (_, None) => model.undo_step(actor, over).is_none(),
    }
}

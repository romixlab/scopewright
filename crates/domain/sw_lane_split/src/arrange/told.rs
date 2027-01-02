//! The way of an edit of the lanes to the timelines that are open.

use super::LaneEdit;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Most edits kept for the timelines that did not take them yet: the oldest goes first.
pub const EDITS_TOLD_MAX: usize = 1_024;

/// The edits of the lanes of each open project `K`, in the order they were made: a timeline that is open holds a layout of its
/// own, and makes each edit in it.
#[derive(Debug)]
pub struct Edits<K> {
    inner: Mutex<Inner<K>>,
}

#[derive(Debug)]
struct Inner<K> {
    /// One more with each edit.
    revision: u64,
    /// The edits, each with its project and the revision it made.
    made: VecDeque<(u64, K, LaneEdit)>,
}

impl<K> Default for Edits<K> {
    fn default() -> Self {
        Self { inner: Mutex::new(Inner { revision: 0, made: VecDeque::new() }) }
    }
}

impl<K: Eq + Copy> Edits<K> {
    fn inner(&self) -> MutexGuard<'_, Inner<K>> {
        // a panic leaves edits that were told whole
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells that `edit` was made in `project`.
    pub fn tell(&self, project: K, edit: LaneEdit) {
        let mut inner = self.inner();
        inner.revision = inner.revision.saturating_add(1);
        let revision = inner.revision;
        if inner.made.len() >= EDITS_TOLD_MAX {
            inner.made.pop_front();
        }
        inner.made.push_back((revision, project, edit));
    }

    /// Another number after each edit, in any project.
    pub fn revision(&self) -> u64 {
        self.inner().revision
    }

    /// The edits made in `project` after the revision `seen`, and the revision now.
    pub fn since(&self, project: K, seen: u64) -> (u64, Vec<LaneEdit>) {
        let inner = self.inner();
        let new = inner.made.iter().filter(|(revision, of, _)| *of == project && *revision > seen);
        (inner.revision, new.map(|(.., edit)| edit.clone()).collect())
    }

    /// Forgets the edits of `project`, which closed.
    pub fn forget(&self, project: K) {
        self.inner().made.retain(|(_, of, _)| *of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_core::TrackId;

    fn shown(track: u64, shows: bool) -> LaneEdit {
        LaneEdit::Show { track: TrackId(track), shows }
    }

    #[test]
    fn a_timeline_is_told_each_edit_of_its_project_once_and_in_order() {
        let edits = Edits::<u8>::default();
        edits.tell(1, shown(1, false));
        let seen = edits.revision();
        assert_eq!(edits.since(1, seen), (seen, Vec::new()), "nothing new");
        edits.tell(1, shown(2, false));
        edits.tell(2, shown(3, false));
        edits.tell(1, shown(2, true));
        let (now, new) = edits.since(1, seen);
        assert_eq!(new, [shown(2, false), shown(2, true)], "of its project alone");
        assert_eq!(edits.since(1, now), (now, Vec::new()));
        edits.forget(1);
        assert_eq!(edits.since(1, seen).1, Vec::new());
    }

    #[test]
    fn the_oldest_edit_goes_where_there_are_too_many() {
        let edits = Edits::<u8>::default();
        for _ in 0..=EDITS_TOLD_MAX {
            edits.tell(1, shown(1, true));
        }
        assert_eq!(edits.since(1, 0).1.len(), EDITS_TOLD_MAX);
    }
}

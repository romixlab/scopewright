//! The choice of lanes in the saved layout of a project, and its way to a timeline that is open.

use crate::choice::{self, Choice, GraphLanes};
use crate::walk::Split;
use eventfull_core::TrackId;
use eventfull_store::LaneTrack;
use eventfull_view::LayoutOwned;
use eventfull_view::numbers::LaneNumbers;
use shrink_wrap::{DeserializeShrinkWrapOwned, Error, SerializeShrinkWrapOwned};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};

/// The name of the layout of a project that keeps none yet.
const FRESH: &str = "session";

/// The layout that a project keeps as `bytes`. One it does not keep yet, or that this version does not read, is the
/// layout a timeline opens with: every lane, the numbers as graphs.
pub fn saved_layout(bytes: Option<&[u8]>) -> LayoutOwned {
    let held = bytes.and_then(|bytes| LayoutOwned::from_ww_bytes_owned(bytes).ok());
    held.unwrap_or_else(|| {
        let mut layout = LayoutOwned::new(FRESH);
        layout.numbers = LaneNumbers::Graphs;
        layout
    })
}

/// `layout` with `choice` for the items of `lane`, as the bytes a project keeps.
///
/// # Errors
///
/// The layout does not encode.
pub fn with_choice(
    mut layout: LayoutOwned,
    (lane, graphs, split): (LaneTrack, &GraphLanes, &Split),
    choice: &Choice,
) -> Result<Vec<u8>, Error> {
    choice::apply(&mut layout, lane, graphs, split, choice);
    layout.to_ww_bytes_owned()
}

/// The last choice made for each track of each open project `K`, for the timelines that show them: one that is open
/// holds a layout of its own, and takes a choice into it.
#[derive(Debug)]
pub struct Made<K> {
    inner: Mutex<Inner<K>>,
}

#[derive(Debug)]
struct Inner<K> {
    /// One more with each choice.
    revision: u64,
    /// The last choice for each track, with the revision it made.
    last: HashMap<(K, TrackId), (u64, Choice)>,
}

impl<K> Default for Made<K> {
    fn default() -> Self {
        Self { inner: Mutex::new(Inner { revision: 0, last: HashMap::new() }) }
    }
}

impl<K: Eq + Hash + Copy> Made<K> {
    /// Tells that `choice` was made for `track` of `project`.
    pub fn tell(&self, project: K, track: TrackId, choice: Choice) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.revision = inner.revision.saturating_add(1);
        let revision = inner.revision;
        inner.last.insert((project, track), (revision, choice));
    }

    /// Another number after each choice, in any project.
    pub fn revision(&self) -> u64 {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).revision
    }

    /// The choices made in `project` after the revision `seen`, in the order they were made, and the revision now.
    pub fn since(&self, project: K, seen: u64) -> (u64, Vec<(TrackId, Choice)>) {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.revision == seen {
            return (seen, Vec::new());
        }
        let new = inner.last.iter().filter(|((of, _), (made, _))| *of == project && *made > seen);
        let mut new: Vec<_> = new.map(|((_, track), (made, choice))| (*made, *track, choice.clone())).collect();
        new.sort_by_key(|(made, ..)| *made);
        (inner.revision, new.into_iter().map(|(_, track, choice)| (track, choice)).collect())
    }

    /// Forgets the choices of `project`, which closed.
    pub fn forget(&self, project: K) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).last.retain(|(of, _), _| *of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::decode::GraphFields;
    use sw_own_types_testkit::{api, status_type};

    #[test]
    fn a_choice_is_kept_in_the_bytes_of_a_project_that_kept_none() {
        let split = Split::of(api(), &status_type(), &GraphFields::default());
        let (lane, graphs) = (LaneTrack::of(TrackId(7)), GraphLanes::default());
        let only = Choice::Only(["mode".to_owned()].into());
        let bytes = with_choice(saved_layout(None), (lane, &graphs, &split), &only).expect("it encodes");
        assert_eq!(choice::chosen(&saved_layout(Some(&bytes)), lane, &graphs, &split), only);
        assert_eq!(choice::chosen(&saved_layout(Some(&[1, 2, 3])), lane, &graphs, &split), Choice::All, "no layout");
    }

    #[test]
    fn a_timeline_is_told_the_last_choice_of_each_track_of_its_project_once() {
        let made = Made::<u8>::default();
        let [one, two] = [TrackId(1), TrackId(2)];
        made.tell(1, one, Choice::All);
        let seen = made.revision();
        assert_eq!(made.since(1, seen), (seen, Vec::new()), "nothing new");
        made.tell(1, one, Choice::Items);
        made.tell(1, one, Choice::All);
        made.tell(2, two, Choice::Items);
        let (now, new) = made.since(1, seen);
        assert_eq!(new, [(one, Choice::All)], "of its project alone, the last");
        assert_eq!(made.since(1, now), (now, Vec::new()));
        made.forget(1);
        assert_eq!(made.since(1, seen).1, Vec::new());
    }
}

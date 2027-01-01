//! What was drawn before, for undo and redo.
//!
//! It is of the plot alone: the undo of the project knows what a caller keeps, not what a hand did here.

use super::Drawn;
use std::collections::VecDeque;

/// The most steps that can be undone; the oldest goes first.
const STEPS_MAX: usize = 100;

/// The steps before what is drawn now, and those undone.
#[derive(Debug, Default)]
pub(super) struct History {
    done: VecDeque<Drawn>,
    undone: Vec<Drawn>,
}

impl History {
    /// Keeps `before`, which a gesture changed. What was undone can't be redone from then on.
    pub(super) fn record(&mut self, before: Drawn) {
        self.undone.clear();
        self.done.push_back(before);
        if self.done.len() > STEPS_MAX {
            self.done.pop_front();
        }
    }

    /// What was drawn a step before `now`.
    pub(super) fn undo(&mut self, now: &Drawn) -> Option<Drawn> {
        let before = self.done.pop_back()?;
        self.undone.push(now.clone());
        Some(before)
    }

    /// What was drawn before the last undo gave `now`.
    pub(super) fn redo(&mut self, now: &Drawn) -> Option<Drawn> {
        let after = self.undone.pop()?;
        self.done.push_back(now.clone());
        Some(after)
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::DrawnPlacesOwned;

    fn at(place: usize) -> Drawn {
        Drawn::Places(DrawnPlacesOwned { unit: String::new(), places: vec![place as f64] })
    }

    #[test]
    fn steps_go_back_and_forth() {
        let mut history = History::default();
        assert_eq!(history.undo(&at(0)), None);
        history.record(at(0));
        history.record(at(1));
        assert_eq!(history.undo(&at(2)), Some(at(1)));
        assert_eq!(history.undo(&at(1)), Some(at(0)));
        assert!(!history.can_undo());
        assert_eq!(history.redo(&at(0)), Some(at(1)));
        assert_eq!(history.redo(&at(1)), Some(at(2)));
        assert_eq!(history.redo(&at(2)), None);
    }

    #[test]
    fn a_new_step_ends_what_was_undone() {
        let mut history = History::default();
        history.record(at(0));
        history.undo(&at(1));
        assert!(history.can_redo());
        history.record(at(0));
        assert!(!history.can_redo());
    }

    #[test]
    fn the_oldest_steps_go_first() {
        let mut history = History::default();
        for step in 0..STEPS_MAX + 5 {
            history.record(at(step));
        }
        let mut now = at(STEPS_MAX + 5);
        let mut undone = 0;
        while let Some(before) = history.undo(&now) {
            now = before;
            undone += 1;
        }
        assert_eq!((undone, now), (STEPS_MAX, at(5)));
    }
}

//! A value of the pose set while the person drags or types it: it is sent once they let go, so that one change is one undo.

/// What is edited, and what of it was asked for.
#[derive(Debug, Clone)]
pub(crate) struct Draft<T> {
    /// The value of the set it was made from.
    of: Option<T>,
    now: Option<T>,
    /// The one that was asked for last; it is not asked for again when it is refused.
    asked: Option<T>,
}

impl<T> Default for Draft<T> {
    fn default() -> Self {
        Self { of: None, now: None, asked: None }
    }
}

impl<T: Clone + PartialEq> Draft<T> {
    /// What to edit: begun anew where the set has another value than before.
    pub(crate) fn follow(&mut self, of: &T) -> &mut T {
        if self.of.as_ref() != Some(of) {
            *self = Self { of: Some(of.clone()), now: Some(of.clone()), asked: None };
        }
        self.now.get_or_insert_with(|| of.clone())
    }

    /// The value to ask for: a new one that `is_settled`, once.
    pub(crate) fn settled(&mut self, is_settled: bool) -> Option<T> {
        if !is_settled || self.now == self.of || self.now == self.asked {
            return None;
        }
        self.asked.clone_from(&self.now);
        self.now.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_asked_for_once_and_only_when_it_is_settled() {
        let mut draft = Draft::default();
        *draft.follow(&1) = 2;
        assert_eq!(draft.settled(false), None, "it is still dragged");
        assert_eq!(draft.settled(true), Some(2));
        assert_eq!(*draft.follow(&1), 2, "it stays while the answer is on its way");
        assert_eq!(draft.settled(true), None);
        assert_eq!(*draft.follow(&2), 2);
        assert_eq!(draft.settled(true), None, "the set has it");
        assert_eq!(*draft.follow(&1), 1, "an undo takes it back");
    }
}

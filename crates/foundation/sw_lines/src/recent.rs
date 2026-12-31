//! The last levels of a line, to decide a bit over a window and not at one point.

use alloc::collections::VecDeque;

/// Most changes kept; those before them count as one level.
const KEPT_MAX: usize = 32;

/// The last changes of one line.
#[derive(Debug, Clone, Default)]
pub struct Recent {
    /// When it changed, and to what; the first is the level before all others.
    changes: VecDeque<(i64, Option<bool>)>,
}

impl Recent {
    /// Forgets everything: the line is at `level` from `at` on.
    pub fn restart(&mut self, at: i64, level: Option<bool>) {
        self.changes.clear();
        self.changes.push_back((at, level));
    }

    /// The line is at `level` from `at` on, which is not before the last change; nothing when it was already.
    pub fn change(&mut self, at: i64, level: Option<bool>) {
        if self.changes.back().is_some_and(|(_, last)| *last == level) {
            return;
        }
        if self.changes.len() >= KEPT_MAX {
            self.changes.pop_front();
        }
        self.changes.push_back((at, level));
    }

    /// The level just before `at`; a change at `at` itself does not count.
    #[must_use]
    pub fn before(&self, at: i64) -> Option<bool> {
        self.changes.iter().rev().find(|(changed, _)| *changed < at).and_then(|(_, level)| *level)
    }

    /// The level the line had for more than half of the `window` ticks before `at`; `None` when that is not known. For an
    /// exact half, and without a window, the level just before `at`.
    #[must_use]
    pub fn decide(&self, at: i64, window: i64) -> Option<bool> {
        let from = at.saturating_sub(window.max(0));
        let (mut until, mut high, mut low) = (at, 0_i64, 0_i64);
        for (changed, level) in self.changes.iter().rev().filter(|(changed, _)| *changed < at) {
            let begin = (*changed).max(from);
            let lasted = until.saturating_sub(begin);
            match level {
                Some(true) => high = high.saturating_add(lasted),
                Some(false) => low = low.saturating_add(lasted),
                None => {}
            }
            until = begin;
            if *changed <= from {
                break;
            }
        }
        let half = window / 2;
        if window > 0 && high > half {
            Some(true)
        } else if window > 0 && low > half {
            Some(false)
        } else {
            self.before(at)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_at_the_edge_itself_comes_after_it() {
        let mut line = Recent::default();
        line.restart(0, Some(false));
        line.change(100, Some(true));
        assert_eq!((line.before(100), line.before(101)), (Some(false), Some(true)));
        assert_eq!(line.decide(100, 0), Some(false));
    }

    #[test]
    fn a_short_dip_before_the_edge_is_outvoted() {
        let mut line = Recent::default();
        line.restart(0, Some(true));
        line.change(95, Some(false));
        assert_eq!(line.before(100), Some(false));
        assert_eq!(line.decide(100, 20), Some(true));
        assert_eq!(line.decide(100, 8), Some(false));
    }

    #[test]
    fn an_unknown_level_is_not_guessed() {
        let mut line = Recent::default();
        line.restart(0, None);
        assert_eq!(line.decide(100, 20), None);
        assert_eq!(Recent::default().decide(100, 20), None);
    }
}

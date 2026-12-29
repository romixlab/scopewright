//! The entries picked in the list: one, or several that a step takes together.

use egui::{Key, Modifiers};
use std::collections::BTreeMap;
use sw_api::sw_api_types::DataPathOwned;

/// How a click picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// The entry clicked, in the place of all others.
    Alone,
    /// The entry beside those picked already; one that is picked is let go.
    Also,
    /// All from the entry picked first to the one clicked.
    UpTo,
}

impl Way {
    /// The way of a click with `modifiers` down.
    pub(crate) const fn of(modifiers: Modifiers) -> Self {
        if modifiers.shift {
            Self::UpTo
        } else if modifiers.command {
            Self::Also
        } else {
            Self::Alone
        }
    }
}

/// What is picked. Transient: it is never saved.
#[derive(Default)]
pub(crate) struct Picks {
    /// The entry the Inspector's place tells of.
    main: Option<DataPathOwned>,
    /// The others, by path.
    further: BTreeMap<String, DataPathOwned>,
}

impl Picks {
    pub(crate) const fn main(&self) -> Option<&DataPathOwned> {
        self.main.as_ref()
    }

    pub(crate) fn is_main(&self, path: &str) -> bool {
        self.main.as_ref().is_some_and(|main| main.0.as_str() == path)
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.is_main(path) || self.further.contains_key(path)
    }

    /// Picks the entry at `path` alone.
    pub(crate) fn set(&mut self, path: DataPathOwned) {
        self.main = Some(path);
        self.further.clear();
    }

    /// Picks the entry at `path` in the `way` of the click, among those `listed` from the top down.
    pub(crate) fn click(&mut self, way: Way, path: DataPathOwned, listed: &[&DataPathOwned]) {
        match way {
            Way::Alone => self.set(path),
            Way::Also => self.turn(path),
            Way::UpTo => {
                let place = |path: &DataPathOwned| listed.iter().position(|other| *other == path);
                let ends = self.main.as_ref().and_then(place).zip(place(&path));
                let Some((from, to)) = ends else {
                    self.set(path);
                    return;
                };
                let between = listed.get(from.min(to)..=from.max(to)).unwrap_or_default();
                let further = between.iter().filter(|path| !self.is_main(&path.0));
                self.further = further.map(|path| (path.0.to_string(), (*path).clone())).collect();
            }
        }
    }

    /// Lets go of the entry at `path` where it is picked, else picks it too.
    fn turn(&mut self, path: DataPathOwned) {
        if self.is_main(&path.0) {
            self.main = self.further.pop_last().map(|(_, path)| path);
        } else if self.further.remove(path.0.as_str()).is_none()
            && let Some(before) = self.main.replace(path)
        {
            self.further.insert(before.0.to_string(), before);
        }
    }

    /// Moves the pick among those `listed` as `key` says: the arrows, Home and End. One entry is picked then.
    pub(crate) fn step(&mut self, key: Key, listed: &[&DataPathOwned]) {
        let Some(last) = listed.len().checked_sub(1) else { return };
        let at = self.main.as_ref().and_then(|main| listed.iter().position(|path| *path == main));
        let to = match (key, at) {
            (Key::ArrowDown, Some(at)) => at.saturating_add(1).min(last),
            (Key::ArrowUp, Some(at)) => at.saturating_sub(1),
            (Key::End, _) => last,
            _ => 0,
        };
        if let Some(path) = listed.get(to) {
            self.set((*path).clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    fn paths() -> Vec<DataPathOwned> {
        let path = |name: &str| DataPathOwned(MaxLen::new(name.to_owned()).expect("a short path"));
        ["a", "b", "c", "d"].map(path).to_vec()
    }

    fn picked(picks: &Picks) -> Vec<&'static str> {
        ["a", "b", "c", "d"].into_iter().filter(|path| picks.has(path)).collect()
    }

    #[test]
    fn a_click_with_ctrl_turns_one_and_a_plain_click_leaves_one() {
        let (all, mut picks) = (paths(), Picks::default());
        let listed: Vec<_> = all.iter().collect();
        for at in [0, 2, 3] {
            picks.click(Way::Also, all[at].clone(), &listed);
        }
        assert_eq!(picked(&picks), ["a", "c", "d"]);
        assert!(picks.is_main("d"), "the one clicked last is told of");
        picks.click(Way::Also, all[3].clone(), &listed);
        assert_eq!(picked(&picks), ["a", "c"]);
        assert!(picks.main().is_some(), "another one is told of");
        picks.click(Way::Alone, all[1].clone(), &listed);
        assert_eq!(picked(&picks), ["b"]);
        picks.click(Way::Also, all[1].clone(), &listed);
        assert!(picks.main().is_none(), "none is left");
    }

    #[test]
    fn a_click_with_shift_picks_all_between_in_both_directions() {
        let (all, mut picks) = (paths(), Picks::default());
        let listed: Vec<_> = all.iter().collect();
        picks.click(Way::UpTo, all[2].clone(), &listed);
        assert_eq!(picked(&picks), ["c"], "nothing was picked before");
        picks.click(Way::UpTo, all[0].clone(), &listed);
        assert_eq!(picked(&picks), ["a", "b", "c"]);
        picks.click(Way::UpTo, all[3].clone(), &listed);
        assert_eq!(picked(&picks), ["c", "d"], "from the same entry on");
        picks.step(Key::ArrowUp, &listed);
        assert_eq!(picked(&picks), ["b"], "the keyboard picks one");
    }
}

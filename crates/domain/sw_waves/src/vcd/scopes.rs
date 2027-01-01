//! The scopes of a file, one in the other, with the signals each has.

use std::collections::{BTreeMap, BTreeSet};
use sw_items::wave::{WAVE_PATH_MAX, WAVE_SCOPES_MAX, WaveScopeOwned};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most scopes that are told apart. A further one counts as the scope around it.
const SCOPES_MAX: usize = 1 << 16;
/// Most scopes one in the other. A deeper one counts as the scope around it.
const DEPTH_MAX: usize = 64;
/// Longest name of a scope or a signal, in bytes.
pub(super) const NAME_MAX: usize = 256;
/// Most bytes of the paths that are listed: what a reader says of a file has at most 64 KiB.
const LIST_MAX: Bytes<u32> = Bytes::new(48 << 10);
/// The bytes of a scope in the list beside its path, at most.
const LISTED: Bytes<u32> = Bytes::new(16);

/// A scope.
#[derive(Debug)]
struct Scope {
    name: String,
    /// The place of the scope around it.
    around: Option<usize>,
    depth: Count<Item, u8>,
    /// The signals in it, those in the scopes inside it not counted.
    signals: Count<Item, u64>,
    /// Whether its signals are taken in.
    is_picked: bool,
}

/// The scopes of a file.
#[derive(Debug, Default)]
pub struct Scopes {
    all: Vec<Scope>,
    /// The place of each by the scope around it and its name.
    known: BTreeMap<(Option<usize>, String), usize>,
    /// Those that the definitions are in now.
    inside: Vec<usize>,
    /// How many more they are in, which count as the last of `inside`.
    deeper: Count<Item, u64>,
    /// Scopes that count as the one around them.
    merged: Count<Item, u64>,
    /// The paths that the person picked; without one, all are.
    picks: BTreeSet<String>,
    /// Those of them that the file has.
    met: BTreeSet<String>,
}

impl Scopes {
    /// The scopes of a file of which only those at the paths `picks` are taken in, with what is inside them; all without a
    /// pick.
    pub(super) fn new(picks: BTreeSet<String>) -> Self {
        Self { picks, ..Self::default() }
    }

    /// Goes into the scope `name` of the one it is in.
    pub(super) fn enter(&mut self, name: &str) {
        let around = self.inside.last().copied();
        let key = (around, name.to_owned());
        let known = self.known.get(&key).copied();
        let place = known.or_else(|| self.add(key));
        match place {
            Some(place) if self.deeper.get() == 0 => self.inside.push(place),
            _ => {
                self.deeper = Count::new(self.deeper.get().saturating_add(1));
                self.merged = Count::new(self.merged.get().saturating_add(1));
            }
        }
    }

    /// The place of a new scope; `None` where there is no room for it.
    fn add(&mut self, key: (Option<usize>, String)) -> Option<usize> {
        if self.deeper.get() > 0 || self.inside.len() >= DEPTH_MAX || self.all.len() >= SCOPES_MAX {
            return None;
        }
        let (around, name) = key.clone();
        let path = around.map_or_else(|| name.clone(), |around| format!("{}.{name}", self.path(around)));
        let is_met = self.picks.contains(&path);
        if is_met {
            self.met.insert(path);
        }
        let is_inside = around.and_then(|around| self.all.get(around)).is_some_and(|around| around.is_picked);
        let scope = Scope {
            name,
            around,
            depth: Count::new(u8::try_from(self.inside.len()).unwrap_or(u8::MAX)),
            signals: Count::new(0),
            is_picked: self.picks.is_empty() || is_met || is_inside,
        };
        self.all.push(scope);
        self.known.insert(key, self.all.len() - 1);
        Some(self.all.len() - 1)
    }

    /// Goes out of the scope it is in. Whether it was in one.
    pub(super) fn leave(&mut self) -> bool {
        if self.deeper.get() > 0 {
            self.deeper = Count::new(self.deeper.get() - 1);
            return true;
        }
        self.inside.pop().is_some()
    }

    /// Counts a signal in the scope it is in. Whether that is picked.
    pub(super) fn count(&mut self) -> bool {
        let Some(scope) = self.inside.last().and_then(|place| self.all.get_mut(*place)) else {
            // a signal outside of every scope
            return self.picks.is_empty();
        };
        scope.signals = Count::new(scope.signals.get().saturating_add(1));
        scope.is_picked
    }

    /// The path of the scope it is in; empty outside of every scope.
    pub(super) fn here(&self) -> String {
        self.inside.last().map(|place| self.path(*place)).unwrap_or_default()
    }

    /// The path of the scope at `place`: its name with those around it.
    fn path(&self, place: usize) -> String {
        let scopes = core::iter::successors(self.all.get(place), |scope| self.all.get(scope.around?));
        let mut names: Vec<&str> = scopes.map(|scope| scope.name.as_str()).collect();
        names.reverse();
        names.join(".")
    }

    /// The picks that the file does not have.
    pub fn missing(&self) -> impl Iterator<Item = &str> {
        self.picks.difference(&self.met).map(String::as_str)
    }

    /// Whether there are picks and the file has none of them.
    pub fn is_none_met(&self) -> bool {
        !self.picks.is_empty() && self.met.is_empty()
    }

    /// The scopes that count as the one around them, as there are too many or they lie too deep.
    pub fn merged(&self) -> Count<Item, u64> {
        self.merged
    }

    /// The signals of each scope with those of the scopes inside it, by place.
    fn totals(&self) -> Vec<u64> {
        let mut totals: Vec<u64> = self.all.iter().map(|scope| scope.signals.get()).collect();
        // a scope stands behind the one around it
        for (place, scope) in self.all.iter().enumerate().rev() {
            let inside = totals.get(place).copied().unwrap_or(0);
            if let Some(around) = scope.around.and_then(|around| totals.get_mut(around)) {
                *around = around.saturating_add(inside);
            }
        }
        totals
    }

    /// The places of the scopes, each behind the one around it and before the next beside that.
    fn in_order(&self) -> Vec<usize> {
        let mut inside: Vec<Vec<usize>> = vec![Vec::new(); self.all.len()];
        let mut open = Vec::new();
        for (place, scope) in self.all.iter().enumerate().rev() {
            match scope.around.and_then(|around| inside.get_mut(around)) {
                Some(around) => around.push(place),
                None => open.push(place),
            }
        }
        let mut order = Vec::with_capacity(self.all.len());
        while let Some(place) = open.pop() {
            order.push(place);
            open.append(inside.get_mut(place).unwrap_or(&mut Vec::new()));
        }
        order
    }

    /// The scopes with signals as a person picks from them, and whether deep ones are left out so that the list stays short.
    pub fn listed(&self) -> (Vec<WaveScopeOwned>, bool) {
        let totals = self.totals();
        let has_signals = |place: &usize| totals.get(*place).is_some_and(|signals| *signals > 0);
        let order: Vec<usize> = self.in_order().into_iter().filter(has_signals).collect();
        let deepest = order.iter().filter_map(|place| self.all.get(*place)).map(|scope| scope.depth.get()).max();
        for depth in (0..=deepest.unwrap_or(0)).rev() {
            let (listed, is_whole) = self.down_to(depth, (&order, &totals));
            if is_whole || depth == 0 {
                return (listed, !is_whole || Some(depth) < deepest);
            }
        }
        (Vec::new(), false)
    }

    /// The scopes of `order` that lie in at most `depth` others, and whether there was room for all.
    fn down_to(&self, depth: u8, (order, totals): (&[usize], &[u64])) -> (Vec<WaveScopeOwned>, bool) {
        let mut listed = Vec::new();
        let mut room = LIST_MAX.get() as usize;
        let near = |place: &&usize| self.all.get(**place).is_some_and(|scope| scope.depth.get() <= depth);
        for place in order.iter().filter(near) {
            let path = self.path(*place);
            let taken = path.len() + LISTED.get() as usize;
            if taken > room || path.len() > WAVE_PATH_MAX || listed.len() >= WAVE_SCOPES_MAX {
                return (listed, false);
            }
            room -= taken;
            listed.push(WaveScopeOwned {
                path: MaxLen::new(path).expect("its length was compared"),
                depth: self.all.get(*place).map_or(Count::new(0), |scope| scope.depth),
                signals: Count::new(totals.get(*place).copied().unwrap_or(0)),
            });
        }
        (listed, true)
    }
}

#[cfg(test)]
mod tests {
    use super::{DEPTH_MAX, Scopes};
    use std::collections::BTreeSet;
    use sw_items::wave::WAVE_SCOPES_MAX;

    fn listed(scopes: &Scopes) -> Vec<(String, u8, u64)> {
        let (listed, _) = scopes.listed();
        listed
            .iter()
            .map(|scope| (scope.path.to_string(), scope.depth.get(), scope.signals.get()))
            .collect()
    }

    #[test]
    fn a_scope_counts_the_signals_inside_it_and_stands_before_them() {
        let mut scopes = Scopes::default();
        scopes.enter("top");
        scopes.enter("a");
        assert!(scopes.count());
        assert!(scopes.leave());
        scopes.enter("b");
        assert!(scopes.count());
        scopes.leave();
        // a scope that is entered again is the same one
        scopes.enter("a");
        scopes.enter("deep");
        assert!(scopes.count());
        assert_eq!(scopes.here(), "top.a.deep");
        for _ in 0..3 {
            assert!(scopes.leave());
        }
        assert!(!scopes.leave(), "it is out of all");
        let rows = [("top", 0, 3), ("top.a", 1, 2), ("top.a.deep", 2, 1), ("top.b", 1, 1)];
        assert_eq!(listed(&scopes), rows.map(|(path, depth, signals)| (path.to_owned(), depth, signals)));
    }

    #[test]
    fn a_pick_takes_what_is_inside_it_alone() {
        let mut scopes = Scopes::new(BTreeSet::from(["top.a".to_owned(), "gone".to_owned()]));
        assert!(!scopes.count(), "outside of every scope");
        scopes.enter("top");
        assert!(!scopes.count());
        scopes.enter("a");
        assert!(scopes.count());
        scopes.enter("deep");
        assert!(scopes.count());
        assert_eq!(scopes.missing().collect::<Vec<_>>(), ["gone"]);
        assert!(!scopes.is_none_met());
    }

    #[test]
    fn scopes_too_deep_count_as_the_one_around_them() {
        let mut scopes = Scopes::default();
        for _ in 0..DEPTH_MAX + 1_000 {
            scopes.enter("s");
        }
        assert!(scopes.count());
        assert_eq!((scopes.inside.len(), scopes.merged().get()), (DEPTH_MAX, 1_000));
        for _ in 0..DEPTH_MAX + 1_000 {
            assert!(scopes.leave());
        }
        assert!(!scopes.leave());
    }

    #[test]
    fn a_long_list_leaves_out_what_lies_deep_and_says_so() {
        let mut scopes = Scopes::default();
        for outer in 0..10 {
            scopes.enter(&format!("chip{outer}"));
            for inner in 0..WAVE_SCOPES_MAX {
                scopes.enter(&format!("cell{inner}"));
                scopes.count();
                scopes.leave();
            }
            scopes.leave();
        }
        let (listed, is_folded) = scopes.listed();
        assert!(is_folded);
        assert_eq!(listed.len(), 10);
        assert!(
            listed.iter().all(|scope| scope.signals.get() == WAVE_SCOPES_MAX as u64),
            "nothing is lost of the count"
        );
    }
}

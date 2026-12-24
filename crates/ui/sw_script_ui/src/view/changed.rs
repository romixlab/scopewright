//! What another writer changed in a script, by its lines.

use std::collections::BTreeSet;

/// Most pairs of lines compared to find what another writer changed. Above it every line between the first and the last
/// change counts as changed.
const COMPARED_MAX: usize = 1_000_000;

/// What another writer changed in the text shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changed {
    /// The text before.
    pub(super) before: String,
    /// The lines of the text shown that were not in it, from 1.
    pub(crate) lines: BTreeSet<u32>,
    /// How many of its lines are gone.
    pub(crate) removed: usize,
}

impl Changed {
    /// What differs in `after` from `before`; `None` when nothing does.
    pub(super) fn between(before: String, after: &str) -> Option<Self> {
        if before == after {
            return None;
        }
        let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
        let head = old.iter().zip(&new).take_while(|(old, new)| old == new).count();
        let (old, new) = (&old[head..], &new[head..]);
        let tail = old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old == new).count();
        let (old, new) = (&old[..old.len() - tail], &new[..new.len() - tail]);
        let same = common(old, new);
        let lines = same.iter().enumerate().filter(|(_, is_same)| !**is_same);
        let lines: BTreeSet<u32> = lines.filter_map(|(at, _)| u32::try_from(head + at + 1).ok()).collect();
        let removed = old.len() - same.iter().filter(|is_same| **is_same).count();
        Some(Self { before, lines, removed })
    }
}

/// For each line of `new`, whether it is one of the longest run of lines `old` and `new` have in the same order.
fn common(old: &[&str], new: &[&str]) -> Vec<bool> {
    let mut same = vec![false; new.len()];
    if old.len().saturating_mul(new.len()) > COMPARED_MAX {
        return same;
    }
    // longest[o][n]: how many lines `old[o..]` and `new[n..]` have in common
    let width = new.len() + 1;
    let mut longest = vec![0_u32; width * (old.len() + 1)];
    for o in (0..old.len()).rev() {
        for n in (0..new.len()).rev() {
            longest[o * width + n] = if old[o] == new[n] {
                longest[(o + 1) * width + n + 1] + 1
            } else {
                longest[(o + 1) * width + n].max(longest[o * width + n + 1])
            };
        }
    }
    let (mut o, mut n) = (0, 0);
    while o < old.len() && n < new.len() {
        if old[o] == new[n] {
            same[n] = true;
            (o, n) = (o + 1, n + 1);
        } else if longest[(o + 1) * width + n] >= longest[o * width + n + 1] {
            o += 1;
        } else {
            n += 1;
        }
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rewrite_too_large_to_compare_is_marked_whole() {
        let old: Vec<String> = (0..1_100).map(|n| format!("a{n}")).collect();
        let new: Vec<String> = (0..1_100).map(|n| format!("b{n}")).collect();
        let changed = Changed::between(old.join("\n"), &new.join("\n")).expect("a change");
        assert_eq!((changed.lines.len(), changed.removed), (1_100, 1_100));
    }
}

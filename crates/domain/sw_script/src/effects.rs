//! The list of what a script does, which a person sees before the first run.
//!
//! The list holds what the check shows. What is left out of it, because there are too many calls or because a path is
//! too long, is never taken as seen: [MORE] stands for it, and a list with [MORE] always counts as grown.

use crate::language::Named;
use std::collections::BTreeSet;
use sw_api_types::{Effects, PATH_MAX};
use sw_script_api::CALLS_MAX;

/// Stands in a list for the calls that do not fit in it. No command has this path.
pub const MORE: &str = "…";

/// The calls a report shows.
#[derive(Debug, Clone)]
pub struct Shown<'c> {
    /// At most [CALLS_MAX] calls, by place.
    pub calls: Vec<&'c Named>,
    /// Whether some are left out, or shown without their path.
    pub more: bool,
}

/// Whether a command with `effects` only reads, which no list has to name.
#[must_use]
pub fn is_harmless(effects: Effects) -> bool {
    effects.is_read()
}

/// The ones of `calls` a report shows. When there are too many, calls that only read are left out first: they cannot
/// push out one that does more.
#[must_use]
pub fn shown(calls: &[Named]) -> Shown<'_> {
    let mut kept: Vec<&Named> = calls.iter().collect();
    kept.sort_by_key(|call| (is_harmless(call.effects), call.at));
    let more = kept.len() > CALLS_MAX || kept.iter().any(|call| is_too_long(call));
    kept.truncate(CALLS_MAX);
    kept.sort_by_key(|call| call.at);
    Shown { calls: kept, more }
}

/// Whether the path of `call` does not fit in a report.
#[must_use]
pub fn is_too_long(call: &Named) -> bool {
    call.path.as_ref().is_some_and(|path| path.len() > PATH_MAX)
}

/// The paths of `calls` a person is asked about, each once, and [MORE] when the report does not show them all.
#[must_use]
pub fn risky(calls: &[Named]) -> BTreeSet<String> {
    let shown = shown(calls);
    let named = shown.calls.iter().filter(|call| !is_harmless(call.effects) && !is_too_long(call));
    let mut risky: BTreeSet<String> = named.filter_map(|call| call.path.clone()).collect();
    if shown.more {
        risky.insert(MORE.to_owned());
    }
    risky
}

/// Whether `now` holds a command that is not in `seen`, or more than was shown: the list grew.
#[must_use]
pub fn grew(seen: &BTreeSet<String>, now: &BTreeSet<String>) -> bool {
    now.contains(MORE) || !now.is_subset(seen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_api::TextPlace;

    fn named(line: u32, path: &str, effects: Effects) -> Named {
        let at = TextPlace { line, column: 1 };
        Named { at, path: Some(path.to_owned()), effects }
    }

    #[test]
    fn a_list_grows_with_a_new_path_only() {
        let first = risky(&[named(1, "a.on", Effects::EDIT), named(2, "a.level", Effects::READ)]);
        assert_eq!(first, BTreeSet::from(["a.on".to_owned()]), "a read is not asked about");
        assert!(!grew(&first, &first), "the same list");
        let second = risky(&[named(1, "a.on", Effects::EDIT), named(2, "a.off", Effects::EDIT)]);
        assert!(grew(&first, &second), "`a.off` is new");
        assert!(!grew(&second, &first), "one less is no growth");
    }

    #[test]
    fn a_path_past_the_limit_counts_as_grown_each_time() {
        let long = "a".repeat(PATH_MAX + 1);
        let now = risky(&[named(1, &long, Effects::EDIT)]);
        assert_eq!(now, BTreeSet::from([MORE.to_owned()]), "the report cannot show the path");
        assert!(grew(&now, &now), "a person never saw it");
    }

    #[test]
    fn many_reads_do_not_push_a_change_out_of_the_list() {
        let mut calls: Vec<_> = (1..=1_000).map(|line| named(line, "a.level", Effects::READ)).collect();
        calls.push(named(1_001, "a.erase", Effects::DESTRUCTIVE));
        let shown = shown(&calls);
        assert_eq!(shown.calls.len(), CALLS_MAX);
        assert!(shown.more, "some reads are left out");
        assert_eq!(shown.calls.last().and_then(|call| call.path.as_deref()), Some("a.erase"));
        let now = risky(&calls);
        assert!(now.contains("a.erase") && grew(&now, &now), "{now:?}");
    }
}

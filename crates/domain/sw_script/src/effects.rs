//! The list of what a script does, which a person sees before the first run.

use crate::language::Named;
use std::collections::BTreeSet;
use sw_api_types::Effects;

/// Whether a command with `effects` only reads, which no list has to name.
#[must_use]
pub fn is_harmless(effects: Effects) -> bool {
    effects.is_read()
}

/// The paths of `calls` a person is asked about, each once.
#[must_use]
pub fn risky(calls: &[Named]) -> BTreeSet<String> {
    calls
        .iter()
        .filter(|call| !is_harmless(call.effects))
        .filter_map(|call| call.path.clone())
        .collect()
}

/// Whether `now` holds a command that is not in `seen`: the list grew.
#[must_use]
pub fn grew(seen: &BTreeSet<String>, now: &BTreeSet<String>) -> bool {
    !now.is_subset(seen)
}

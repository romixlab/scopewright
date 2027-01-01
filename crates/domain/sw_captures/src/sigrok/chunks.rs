//! Which files of a session file hold the samples of a channel, in the order of their time.

use crate::told::Told;
use crate::zip::Entry;
use std::collections::BTreeMap;
use ww_si::Bytes;

/// The files in which the samples of a channel lie.
#[derive(Debug, Clone, Default)]
pub(super) struct Chunks {
    /// In the order of their time.
    pub entries: Vec<Entry>,
    /// The bytes they have together, once unpacked.
    pub len: Bytes<u64>,
}

/// Those of `entries` that are called `file`, or `file` with a number from 1 on behind it.
///
/// The numbers have no holes. Nothing tells how long a missing one was, so what is behind it is left out.
pub(super) fn chunks(entries: &[Entry], file: &str, told: &mut Told) -> Chunks {
    let number = |entry: &Entry| entry.name.strip_prefix(file)?.strip_prefix('-')?.parse::<u32>().ok();
    let numbered: BTreeMap<u32, &Entry> = entries.iter().filter_map(|entry| Some((number(entry)?, entry))).collect();
    let whole = entries.iter().find(|entry| entry.name == file);
    let found: Vec<Entry> = match whole {
        Some(entry) => vec![entry.clone()],
        None => (1..).map_while(|number| numbered.get(&number).copied()).cloned().collect(),
    };
    let behind = numbered.keys().filter(|number| **number as usize > found.len()).count();
    if whole.is_none() && behind > 0 {
        told.left_out(format!(
            "{file}-{} is missing from the file. {behind} parts behind it are left out, as their time is not known.",
            found.len() + 1
        ));
    }
    let len = found.iter().fold(0, |sum: u64, entry| sum.saturating_add(entry.len.get()));
    Chunks { entries: found, len: Bytes::new(len) }
}

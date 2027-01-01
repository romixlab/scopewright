//! The levels that the signals of a bank are said to have where the bank begins, and behind a stretch without data.

use super::{Change, InOrder, first_ordinal, push_words};
use eventfull_store::{BankChunk, BankReader, OpenBank, RunReader};
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::bank::BANK_SIGNALS_MAX;
use ww_tape::levels::{BankShape, LevelBuf, Planes};

/// The bit of an ordinal that marks a level stated: the store numbers the changes alone, from 0 on.
const STATED: u64 = 1 << 63;
/// The bits of the signal's number in such an ordinal.
const SIGNAL_BITS: u32 = 20;

const _: () = assert!(BANK_SIGNALS_MAX <= 1 << SIGNAL_BITS, "the number of every signal fits");

/// What names a level stated for good: the ordinal of the first change behind it, and its signal.
///
/// Two stretches without data with no change between them share the name, and it leads to the first of both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Name {
    pub(super) first: u64,
    pub(super) signal: u32,
}

impl Name {
    /// The ordinal of the item.
    pub(super) fn ordinal(self) -> u64 {
        STATED | (self.first << SIGNAL_BITS) | u64::from(self.signal)
    }

    /// The name in `ordinal`; `None` for that of a change.
    pub(super) fn of(ordinal: u64) -> Option<Self> {
        let name = ordinal.checked_sub(STATED)?;
        let signal = u32::try_from(name & ((1 << SIGNAL_BITS) - 1)).ok()?;
        Some(Self { first: name >> SIGNAL_BITS, signal })
    }
}

/// Whether `ordinal` names a level that a bank of signals states where it begins, so that it numbers no change.
#[must_use]
pub fn is_stated(ordinal: u64) -> bool {
    Name::of(ordinal).is_some()
}

/// Whether what unit `unit` of `bank` states at its start was not known before: it is the first of the bank, or data is missing
/// before it. Where a rule let go of the chunk before, the levels only hold on.
pub(super) fn is_beginning(bank: &BankReader, unit: usize) -> bool {
    let chunks = bank.chunks();
    let first = first_ordinal(bank, unit);
    let Some(before) = unit.checked_sub(1).and_then(|before| chunks.get(before)) else {
        return first == 0;
    };
    let start = chunks.get(unit).map(|chunk| chunk.first_tick).or_else(|| bank.open().map(OpenBank::start));
    start.is_some_and(|start| start > before.latest_end) && first == before.end_item()
}

/// How many levels chunk `unit` of `bank` states as items. None of one that does not read: an item of it tells why.
pub(super) fn count(run: &RunReader, bank: &BankReader, unit: usize) -> Count<Item, u64> {
    if !is_beginning(bank, unit) {
        return Count::new(0);
    }
    let Ok(Some(chunk)) = run.bank_chunk(bank, unit) else {
        return Count::new(0);
    };
    let mut level = LevelBuf::default();
    let signals = (0_u32..).zip(bank.shape().signals());
    Count::new(signals.filter(|(signal, _)| chunk.level_at_start(*signal, &mut level)).count() as u64)
}

/// Takes what `chunk`, which starts at `start`, states.
pub(super) fn take(all: &mut InOrder, shape: &BankShape, (start, chunk): (i64, &BankChunk)) {
    let mut level = LevelBuf::default();
    for (signal, of) in (0_u32..).zip(shape.signals()) {
        if chunk.level_at_start(signal, &mut level) {
            state(all, (start, signal), (level.planes(), of.width.words()));
        }
    }
}

/// Takes what `open` states.
pub(super) fn take_open(all: &mut InOrder, shape: &BankShape, open: &OpenBank) {
    for (signal, of) in (0_u32..).zip(shape.signals()) {
        if let Some(level) = open.level(signal) {
            state(all, (open.start(), signal), (level, of.width.words()));
        }
    }
}

fn state(all: &mut InOrder, (tick, signal): (i64, u32), (level, width): (Planes<'_>, usize)) {
    all.changes.push(Change { is_stated: true, tick, signal, at: all.words.len() });
    push_words(&mut all.words, level, width);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_in_its_ordinal_and_a_change_has_none() {
        let name = Name { first: 70_000, signal: 1_048_575 };
        assert_eq!(Name::of(name.ordinal()), Some(name));
        assert_eq!(Name::of(70_000), None);
    }
}

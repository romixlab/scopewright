//! Where the changes of each signal stand in a block.

use super::kind;
use crate::bytes::{Cursor, Fault};
use std::collections::BTreeMap;

/// A stretch of the changes of a block: where it begins and ends, from the byte before the first of them.
pub(super) type Span = (u64, u64);

/// Where the changes stand.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Places {
    /// The place of each signal that has changes of its own among the widths, and where they begin. Both rise.
    own: Vec<(u32, u64)>,
    /// Signals that are asked for and have the same changes as another.
    same: BTreeMap<u32, u32>,
    /// Where the last one ends.
    end: u64,
}

impl Places {
    /// Reads the `table` of a block of this `kind`, whose changes end at `end`. Of the signals with the changes of another only
    /// those are kept that `is_wanted` names.
    pub(super) fn read((kind, table): (u8, &[u8]), end: u64, is_wanted: impl Fn(u32) -> bool) -> Result<Self, Fault> {
        let mut places = Self { end, ..Self::default() };
        let mut cursor = Cursor::new(table);
        let mut next = (0_u32, 0_u64);
        let mut last = None;
        while !cursor.is_empty() {
            let entry = if kind == kind::CHANGES_SIGNED {
                signed(&mut cursor, &mut last)?
            } else {
                plain(&mut cursor)?
            };
            next = places.add(entry, next, &is_wanted).ok_or(Fault::Damaged)?;
        }
        Ok(places)
    }

    /// Adds what `entry` says of the next `signal`, where the last changes before it begin at `begin`. The signal behind it, and
    /// where its own changes begin; `None` where there can be no such.
    fn add(&mut self, entry: Entry, (signal, begin): (u32, u64), is_wanted: impl Fn(u32) -> bool) -> Option<(u32, u64)> {
        match entry {
            Entry::Own(more) => {
                let begin = begin.checked_add(more)?;
                self.own.push((signal, begin));
                Some((signal.checked_add(1)?, begin))
            }
            Entry::Same(other) => {
                if is_wanted(signal) {
                    self.same.insert(signal, other);
                }
                Some((signal.checked_add(1)?, begin))
            }
            Entry::None(signals) => Some((signal.checked_add(u32::try_from(signals).ok()?)?, begin)),
        }
    }

    /// Where the changes of `signal` stand; `None` where it has none.
    pub(super) fn of(&self, signal: u32) -> Option<Result<Span, Fault>> {
        let other = self.same.get(&signal);
        let signal = other.copied().unwrap_or(signal);
        let Ok(place) = self.own.binary_search_by_key(&signal, |(signal, _)| *signal) else {
            // one that is as another needs that to have changes
            return other.map(|_| Err(Fault::Damaged));
        };
        let begin = self.own.get(place).map_or(0, |(_, begin)| *begin);
        let end = self.own.get(place + 1).map_or(self.end, |(_, begin)| *begin);
        // the byte before the first says how all are packed
        Some(if begin > 0 && begin < end && end <= self.end {
            Ok((begin, end))
        } else {
            Err(Fault::Damaged)
        })
    }
}

/// An entry of the table.
enum Entry {
    /// The changes of the next signal begin so much behind those of the one before.
    Own(u64),
    /// They are those of this signal.
    Same(u32),
    /// So many signals have none.
    None(u64),
}

/// Reads an entry of the newest kind of table, in which a `last` signal that others are like need not be said again.
fn signed(cursor: &mut Cursor<'_>, last: &mut Option<u32>) -> Result<Entry, Fault> {
    let is_one = cursor.rest().first().is_some_and(|byte| byte & 1 == 1);
    if !is_one {
        return Ok(Entry::None(cursor.varint()? >> 1));
    }
    let number = cursor.signed()? >> 1;
    if let Ok(more) = u64::try_from(number)
        && more > 0
    {
        return Ok(Entry::Own(more));
    }
    if number < 0 {
        *last = Some(u32::try_from(-(number + 1)).ok().ok_or(Fault::Damaged)?);
    }
    last.map(Entry::Same).ok_or(Fault::Damaged)
}

/// Reads an entry of an older kind of table.
fn plain(cursor: &mut Cursor<'_>) -> Result<Entry, Fault> {
    let number = cursor.varint()?;
    Ok(match (number, number & 1) {
        (0, _) => {
            let other = cursor.varint()?.checked_sub(1).and_then(|other| u32::try_from(other).ok());
            Entry::Same(other.ok_or(Fault::Damaged)?)
        }
        (_, 1) => Entry::Own(number >> 1),
        _ => Entry::None(number >> 1),
    })
}

#[cfg(test)]
mod tests {
    use super::{Fault, Places, kind};

    #[test]
    fn both_tables_say_the_same() {
        // the first at 1, two without, the next at 6, and two that are as the first
        let signed = Places::read((kind::CHANGES_SIGNED, &[3, 4, 11, 0x7f, 1]), 9, |_| true).expect("it reads");
        let plain = Places::read((kind::CHANGES_ALIASED, &[3, 4, 11, 0, 1, 0, 1]), 9, |_| true).expect("it reads");
        assert_eq!(signed, plain);
        let all: Vec<_> = (0..7).map(|signal| signed.of(signal)).collect();
        let (first, second) = (Some(Ok((1, 6))), Some(Ok((6, 9))));
        assert_eq!(all, [first, None, None, second, first, first, None]);
    }

    #[test]
    fn a_damaged_table_is_refused() {
        let read = |kind, table: &[u8]| Places::read((kind, table), 9, |_| true);
        // as the last one, without a last one
        assert_eq!(read(kind::CHANGES_SIGNED, &[1]), Err(Fault::Damaged));
        assert_eq!(read(kind::CHANGES_ALIASED, &[0, 0]), Err(Fault::Damaged));
        // more signals than can be counted
        assert_eq!(read(kind::CHANGES, &[0xfe, 0xff, 0xff, 0xff, 0xff, 1]), Err(Fault::Damaged));
        let past = read(kind::CHANGES, &[41]).expect("it reads");
        assert_eq!(past.of(0), Some(Err(Fault::Damaged)), "behind the end");
        let none = read(kind::CHANGES_ALIASED, &[0, 2]).expect("it reads");
        assert_eq!(none.of(0), Some(Err(Fault::Damaged)), "as one without changes");
    }
}

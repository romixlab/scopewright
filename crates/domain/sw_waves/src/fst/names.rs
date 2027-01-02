//! The scopes and signals of a file, and how the values of each signal are written.

use super::head::FstError;
use crate::bytes::{Cursor, Fault};
use crate::names::name as short;
use crate::scopes::Scopes;
use crate::signals::{Defined, Signals, count};
use std::collections::BTreeSet;
use ww_si::Count;
use ww_si::units::Item;

/// What an entry is, as the file numbers it. Each lower number is a kind of signal.
mod entry {
    pub const SIGNAL_LAST: u8 = 29;
    pub const NOTE: u8 = 252;
    pub const NOTE_END: u8 = 253;
    pub const SCOPE: u8 = 254;
    pub const LEAVE: u8 = 255;
}

/// The kinds of signals that are not rows of bits.
const EVENT: u8 = 0;
const PORT: u8 = 18;
/// The words for the kinds of signals, by their numbers.
const SIGNAL_KINDS: [&str; SIGNAL_KINDS_LEN] = [
    "event",
    "integer",
    "parameter",
    "real",
    "real_parameter",
    "reg",
    "supply0",
    "supply1",
    "time",
    "tri",
    "triand",
    "trior",
    "trireg",
    "tri0",
    "tri1",
    "wand",
    "wire",
    "wor",
    "port",
    "sparray",
    "realtime",
    "string",
    "bit",
    "logic",
    "int",
    "shortint",
    "longint",
    "byte",
    "enum",
    "shortreal",
];
/// How many they are.
const SIGNAL_KINDS_LEN: usize = entry::SIGNAL_LAST as usize + 1;
/// The words for the kinds of scopes, by their numbers.
const SCOPE_KINDS: [&str; 22] = [
    "module",
    "task",
    "function",
    "begin",
    "fork",
    "generate",
    "struct",
    "union",
    "class",
    "interface",
    "package",
    "program",
    "architecture",
    "procedure",
    "function",
    "record",
    "process",
    "block",
    "generate",
    "generate",
    "generate",
    "package",
];
/// The word for a scope of a kind that is not known.
const SCOPE: &str = "scope";
/// The notes that name a place in a source by a number instead of a text.
const SOURCE_NOTES: [u8; 2] = [4, 5];
/// The width that stands for values of any length, which are texts.
pub(super) const ANY_WIDTH: u32 = u32::MAX;

/// The scopes and signals.
#[derive(Debug)]
pub(super) struct Names {
    pub(super) signals: Signals,
    /// Scopes left that were not entered.
    pub(super) damaged: Count<Item, u64>,
}

/// The code of the signal whose width stands at `place`.
pub(super) fn code(place: u32) -> [u8; 4] {
    place.to_be_bytes()
}

/// Reads all `entries`. The `widths` say how the values of each signal are written: 0 for a real number.
pub(super) fn read(entries: &[u8], widths: &[u32], picks: BTreeSet<String>) -> Result<Names, FstError> {
    let mut names = Names {
        signals: Signals::new(Scopes::new(picks)),
        damaged: Count::new(0),
    };
    let mut cursor = Cursor::new(entries);
    // the signals so far, each of which that is no second name has the next width
    let mut own = 0_u32;
    while !cursor.is_empty() {
        let read = names.entry(&mut cursor, widths, &mut own);
        read.ok().ok_or(FstError::Damaged("names"))?;
    }
    Ok(names)
}

impl Names {
    fn entry(&mut self, cursor: &mut Cursor<'_>, widths: &[u32], own: &mut u32) -> Result<(), Fault> {
        match cursor.byte()? {
            entry::SCOPE => self.scope(cursor),
            entry::LEAVE => {
                if !self.signals.scopes.leave() {
                    count(&mut self.damaged);
                }
                Ok(())
            }
            entry::NOTE => note(cursor),
            entry::NOTE_END => Ok(()),
            kind @ ..=entry::SIGNAL_LAST => self.signal(kind, cursor, (widths, own)),
            _ => Err(Fault::Damaged),
        }
    }

    /// Goes into a scope.
    fn scope(&mut self, cursor: &mut Cursor<'_>) -> Result<(), Fault> {
        // its kind, and behind its name that of what it is an instance of
        let kind = SCOPE_KINDS.get(usize::from(cursor.byte()?)).unwrap_or(&SCOPE);
        let name = name(cursor.until_zero()?);
        cursor.until_zero()?;
        self.signals.scopes.enter(kind, &name);
        Ok(())
    }

    /// Reads a signal of this `kind`.
    fn signal(&mut self, kind: u8, cursor: &mut Cursor<'_>, (widths, own): (&[u32], &mut u32)) -> Result<(), Fault> {
        // whether it goes in or out
        cursor.byte()?;
        let name = name(cursor.until_zero()?);
        // its width, which the widths say too
        cursor.varint()?;
        let place = place(cursor.varint()?, own).ok_or(Fault::Damaged)?;
        let width = *widths.get(place as usize).ok_or(Fault::Damaged)?;
        let type_name = SIGNAL_KINDS.get(usize::from(kind)).ok_or(Fault::Damaged)?;
        let kind = kind_of(kind, width);
        self.signals.define(Defined {
            kind,
            type_name,
            width: &width.to_string(),
            code: &code(place),
            name: &name,
        });
        Ok(())
    }
}

/// The place of the width of a signal that names the signal `other`, behind `own` signals with a width of their own; `None`
/// where there is no such signal.
fn place(other: u64, own: &mut u32) -> Option<u32> {
    let Some(other) = other.checked_sub(1) else {
        // it names none, so the next width is its own
        let place = *own;
        *own = own.checked_add(1)?;
        return Some(place);
    };
    u32::try_from(other).ok().filter(|place| *place < *own)
}

/// The word for a signal that the file calls `kind` and whose values are written in this `width`.
fn kind_of(kind: u8, width: u32) -> &'static str {
    match (kind, width) {
        (PORT, _) => "port",
        (_, 0) => "real",
        (_, ANY_WIDTH) => "string",
        (EVENT, _) => "event",
        _ => "wire",
    }
}

/// Reads over a note: a comment, a place in a source, the literals of a type.
fn note(cursor: &mut Cursor<'_>) -> Result<(), Fault> {
    let [kind, detail] = cursor.array()?;
    if kind == 0 && SOURCE_NOTES.contains(&detail) {
        cursor.varint()?;
        cursor.byte()?;
    } else {
        cursor.until_zero()?;
    }
    cursor.varint()?;
    Ok(())
}

/// The name that `bytes` write: `data [7:0]` is `data[7:0]`, and `\a+b` of Verilog is `a+b`.
fn name(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace(" [", "[");
    let text = text.strip_prefix('\\').unwrap_or(&text).trim_end();
    if text.is_empty() { "unnamed".to_owned() } else { short(text) }
}

#[cfg(test)]
mod tests {
    use super::{ANY_WIDTH, BTreeSet, FstError, read};
    use crate::signals::Kind;
    use crate::time::Step;
    use sw_items::wave::WaveWidth;

    #[test]
    fn notes_are_read_over_and_a_second_name_makes_no_width() {
        let entries = [
            &b"\xfe\x00top\x00\x00"[..],
            // a comment, then a place in a source by its number
            b"\xfc\x00\x00words\x00\x07\xfc\x00\x05\x81\x01\x00\x02\xfd",
            b"\x10\x00clk\x00\x01\x00",
            b"\x10\x01again\x00\x01\x01",
            b"\x05\x00\\q [3:0]\x00\x04\x00",
            b"\x03\x00u\x00\x08\x00\xff",
            b"\x15\x00\x00\x00\x00\x00\x00e\x00\x01\x00",
        ];
        let names = read(&entries.concat(), &[1, 4, 0, ANY_WIDTH, 1], BTreeSet::new()).expect("it reads");
        let taken: Vec<_> = names.signals.taken().iter().map(|signal| (signal.label.as_str(), signal.kind)).collect();
        let bits = |width| Kind::Levels(WaveWidth::new(width));
        let kinds = [
            ("top.clk", bits(1)),
            ("top.q[3:0]", bits(4)),
            ("top.u", Kind::Number),
            ("unnamed", Kind::Text),
            ("e", Kind::Event),
        ];
        assert_eq!(taken, kinds);
        let words: Vec<_> = names.signals.taken().iter().map(|signal| signal.type_name.as_str()).collect();
        assert_eq!(words, ["wire", "reg", "real", "string", "event"]);
        assert_eq!(
            names.signals.twins(Step::of("1 ps").expect("a step")).texts(),
            ["top.again is the same signal as top.clk."]
        );
    }

    #[test]
    fn a_signal_without_a_width_is_refused() {
        for entries in [&b"\x10\x00a\x00\x01\x00"[..], b"\x10\x00a\x00\x01\x03", b"\x10\x00a", b"\x64"] {
            let error = read(entries, &[], BTreeSet::new()).expect_err("it has no width");
            assert_eq!(error, FstError::Damaged("names"));
        }
    }
}

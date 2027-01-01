//! A change of a signal as a person and an agent read it: the signal's name with its scopes, its value, each bit.

use super::{PLANES, SIGNAL_BYTES};
use core::fmt::Write as _;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_describe::{Description, FieldDef, FieldValue};
use ww_tape::bank::{LevelsDefOwned, SignalNameOwned, ValueNamesOwned};

/// The fields of a change. Those of the value are named as on a lane of one signal.
pub(crate) const FIELDS: &[FieldDef] = &[
    FieldDef::text("signal"),
    FieldDef::text("value"),
    FieldDef::text("bits"),
    FieldDef::integer("number", ""),
    FieldDef::text("name"),
];

/// Most bits one change writes letter by letter; of a wider signal the highest ones.
const LETTERS_MAX: u32 = 1_024;

/// Class of a value of 0 and 1 alone.
const KNOWN: u8 = 0;
/// Class of a value with a bit that is neither.
const UNKNOWN: u8 = 1;

/// How the signals of a bank are told.
#[derive(Clone, Debug)]
pub(crate) struct Signals(Arc<Vec<Named>>);

#[derive(Debug)]
struct Named {
    path: String,
    width: u32,
    /// The names of its values, by their letters.
    values: BTreeMap<String, String>,
}

impl Signals {
    pub(crate) fn of(bank: &LevelsDefOwned) -> Self {
        let mut names: BTreeMap<u32, &SignalNameOwned> = BTreeMap::new();
        for name in &bank.names {
            // a signal seen at many places of a design goes by the first
            names.entry(name.signal.0).or_insert(name);
        }
        let named = (0_u32..).zip(&bank.signals).map(|(number, signal)| Named {
            path: names.get(&number).map_or_else(|| number.to_string(), |name| signal_path(bank, name)),
            width: signal.width.0,
            values: signal
                .value_names
                .0
                .checked_sub(1)
                .and_then(|at| bank.value_names.get(usize::try_from(at).ok()?))
                .map(by_letters)
                .unwrap_or_default(),
        });
        Self(Arc::new(named.collect()))
    }

    /// The change in `payload`: the name of its signal, and what it says. `None` for bytes that are no change of the bank.
    pub(crate) fn tell(&self, payload: &[u8]) -> Option<(&str, Description)> {
        let (signal, levels) = payload.split_first_chunk::<SIGNAL_BYTES>()?;
        let signal = self.0.get(usize::try_from(u32::from_le_bytes(*signal)).ok()?)?;
        let level = Level::read(levels, signal.width)?;
        let (letters, number) = (level.letters(), level.number());
        let value = level.text(&letters);
        let named = signal.values.get(&letters);
        let shown = named.unwrap_or(&value);
        let class = if level.is_known() { KNOWN } else { UNKNOWN };
        let mut told = Description::new(format!("{}={shown}", signal.path), shown.clone(), class);
        told.text("signal", signal.path.clone());
        told.text("value", value.clone());
        told.text("bits", letters);
        if let Some(value) = number {
            told.field("number", FieldValue::Integer { value, unit: "".into() });
        }
        if let Some(named) = named {
            told.text("name", named.clone());
        }
        Some((&signal.path, told))
    }
}

fn by_letters(names: &ValueNamesOwned) -> BTreeMap<String, String> {
    names.names.iter().map(|value| (value.levels.clone(), value.name.clone())).collect()
}

/// The name of a signal of `bank` behind the scopes it stands in: `top.cpu.clk`.
pub fn signal_path(bank: &LevelsDefOwned, name: &SignalNameOwned) -> String {
    let mut path = vec![name.name.as_str()];
    let mut above = name.scope.0;
    // each scope stands behind the one around it, so the numbers fall and the way up ends
    while let Some(scope) = above.checked_sub(1).and_then(|at| bank.scopes.get(usize::try_from(at).ok()?)) {
        path.push(&scope.name);
        above = scope.parent.0.min(above - 1);
    }
    path.reverse();
    path.join(".")
}

/// The level of a signal: its four planes.
struct Level {
    planes: [Vec<u64>; PLANES],
    width: u32,
}

impl Level {
    /// The level in `bytes`, the planes one after the other; `None` where they are not those of `width` wires.
    fn read(bytes: &[u8], width: u32) -> Option<Self> {
        let words = usize::try_from(width.div_ceil(u64::BITS)).ok()?;
        let plane_bytes = words * size_of::<u64>();
        if width == 0 || bytes.len() != plane_bytes * PLANES {
            return None;
        }
        let mut planes = [const { Vec::new() }; PLANES];
        for (plane, bytes) in planes.iter_mut().zip(bytes.chunks_exact(plane_bytes)) {
            let words = bytes.as_chunks::<{ size_of::<u64>() }>().0;
            plane.extend(words.iter().map(|word| u64::from_le_bytes(*word)));
        }
        Some(Self { planes, width })
    }

    /// Whether every wire is 0 or 1, driven strongly.
    fn is_known(&self) -> bool {
        let [_, beyond @ ..] = &self.planes;
        beyond.iter().flatten().all(|word| *word == 0)
    }

    /// The letter of wire `wire`, `?` for planes no level has.
    fn letter(&self, wire: u32) -> char {
        let bit = |plane: &Vec<u64>| {
            let word = plane.get(usize::try_from(wire / u64::BITS).unwrap_or(usize::MAX)).copied().unwrap_or(0);
            word >> (wire % u64::BITS) & 1 == 1
        };
        match self.planes.each_ref().map(bit) {
            [false, false, false, false] => '0',
            [true, false, false, false] => '1',
            [false, true, false, false] => 'Z',
            [true, true, false, false] => 'X',
            [false, false, true, false] => 'L',
            [true, false, true, false] => 'H',
            [true, true, true, false] => 'W',
            [true, true, false, true] => 'U',
            [true, true, true, true] => '-',
            _ => '?',
        }
    }

    /// The letters of its wires, the highest first.
    fn letters(&self) -> String {
        (self.width.saturating_sub(LETTERS_MAX)..self.width).rev().map(|wire| self.letter(wire)).collect()
    }

    /// Its value: the letter of one wire, hex where every wire of several is known, else the letters.
    fn text(&self, letters: &str) -> String {
        if self.width == 1 || !self.is_known() {
            return letters.to_owned();
        }
        let digits = usize::try_from(self.width.div_ceil(4)).unwrap_or(usize::MAX);
        let mut hex = String::new();
        let [value, ..] = &self.planes;
        for word in value.iter().rev() {
            write!(hex, "{word:016X}").expect("a String takes any text");
        }
        format!("0x{}", hex.get(hex.len().saturating_sub(digits)..).unwrap_or(&hex))
    }

    /// Its value as a number, where every wire is known and it fits.
    fn number(&self) -> Option<i64> {
        let [value, ..] = &self.planes;
        let (low, high) = value.split_first()?;
        let fits = self.is_known() && high.iter().all(|word| *word == 0);
        fits.then(|| i64::try_from(*low).ok())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(width: u32, planes: [u64; PLANES]) -> Level {
        let bytes: Vec<u8> = planes.iter().flat_map(|plane| plane.to_le_bytes()).collect();
        Level::read(&bytes, width).expect("a level")
    }

    #[test]
    fn a_wire_is_its_letter_and_a_known_bus_is_hex() {
        assert_eq!(level(1, [1, 0, 0, 0]).letters(), "1");
        assert_eq!(level(1, [1, 1, 0, 1]).letters(), "U");
        let bus = level(12, [0xA5, 0, 0, 0]);
        assert_eq!((bus.text(&bus.letters()), bus.number()), ("0x0A5".to_owned(), Some(0xA5)));
    }

    #[test]
    fn a_bus_with_an_unknown_wire_is_its_letters_and_no_number() {
        let bus = level(4, [0b0110, 0b0100, 0, 0]);
        assert_eq!((bus.text(&bus.letters()), bus.number()), ("0X10".to_owned(), None));
    }

    #[test]
    fn bytes_of_another_width_are_no_level() {
        assert!(Level::read(&[0; 32], 65).is_none(), "65 wires take two words a plane");
        assert!(Level::read(&[0; 32], 0).is_none());
    }
}

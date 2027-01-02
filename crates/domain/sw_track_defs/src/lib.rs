//! Definitions of tracks that a capture adds: the root of their keys, and a bank of digital signals, one track that holds the changes
//! of many signals, each with its width, its name and the scope it stands in.

use eventfull_core::{ItemsOwned, TrackKindOwned};
use eventfull_time::Ticks;
use std::num::NonZeroU16;
use wire_weaver::shrink_wrap::UNib32;
use ww_si::Count;
use ww_si::units::Channel;
use ww_tape::bank::{LevelsDefOwned, ScopeDefOwned, SignalDefOwned, SignalLevels, SignalNameOwned};
use ww_tape::{ClockNum, DimensionOwned, Element, ElementDesc, Segment, TrackDefOwned, TrackNum, TrackRepeat};

/// The namespace of the keys of this app's own tracks: a lane keeps its key over every recording.
pub const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;
/// The last segment of a bank's key: a bank and a series of bits of one label are two lanes, as a lane is of one kind.
const BANK_SEGMENT: &str = "bank";
/// Most signals of a bank that one lane shows as its rows, a row for each.
pub const BANK_ROWS_MAX: Count<Channel, u16> = Count::new(256);

/// One signal of a bank.
#[derive(Clone, Copy, Debug)]
pub struct BankSignalShape<'a> {
    /// The scopes it stands in, the outermost first; none for one at the top.
    pub scope: &'a [&'a str],
    /// Its name; empty for one without.
    pub name: &'a str,
    /// Its wires.
    pub width: NonZeroU16,
    /// The levels its wires may take.
    pub levels: SignalLevels,
}

/// The shape of a bank of signals: where it sits and what signals it has.
#[derive(Clone, Copy, Debug)]
pub struct BankTrack<'a> {
    /// The track's label, also the first segment of its key.
    pub label: &'a str,
    /// What tells it from the other banks of its label, in ascending order of name.
    pub dimensions: &'a [(&'a str, &'a str)],
    /// Its signals, by their numbers in the bank.
    pub signals: &'a [BankSignalShape<'a>],
    /// How late a change may be told: the time of a sample of a sampled bank, 0 where the times are exact.
    pub early: Ticks,
}

impl BankTrack<'_> {
    /// The track's definition as track `number` on clock `clock`.
    pub fn def(&self, (number, clock): (u32, u32)) -> TrackDefOwned {
        let mut segments = vec![Segment::Name(self.label)];
        segments.extend(self.dimensions.iter().map(|(_, value)| Segment::Name(value)));
        segments.push(Segment::Name(BANK_SEGMENT));
        TrackDefOwned {
            number: TrackNum::new(number),
            key: ww_tape::track_key(TRACK_KEY_ROOT, &segments),
            clock: ClockNum::new(clock),
            dimensions: self
                .dimensions
                .iter()
                .map(|(name, value)| DimensionOwned { name: (*name).into(), value: (*value).into() })
                .collect(),
            items: ItemsOwned::RawBytes,
            label: self.label.into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Levels(self.levels()),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        }
    }

    /// What the definition says of the signals. In it, a number of a scope is its place plus one.
    fn levels(&self) -> LevelsDefOwned {
        let mut scopes: Vec<ScopeDefOwned> = Vec::new();
        let mut names = Vec::new();
        for (signal, shape) in (0_u32..).zip(self.signals) {
            let scope = shape.scope.iter().fold(0, |parent, name| scope_in(&mut scopes, parent, name));
            if !shape.name.is_empty() {
                names.push(SignalNameOwned {
                    signal: UNib32(signal),
                    scope: UNib32(scope),
                    name: shape.name.to_owned(),
                    range: None,
                });
            }
        }
        let signal = |shape: &BankSignalShape<'_>| SignalDefOwned {
            width: UNib32(u32::from(shape.width.get())),
            levels: shape.levels,
            type_name: String::new(),
            value_names: UNib32(0),
        };
        LevelsDefOwned {
            signals: self.signals.iter().map(signal).collect(),
            scopes,
            names,
            value_names: Vec::new(),
            early: self.early.0.unsigned_abs(),
        }
    }
}

/// The number of the scope `name` in the scope `parent` of `scopes`, added where it is new.
fn scope_in(scopes: &mut Vec<ScopeDefOwned>, parent: u32, name: &str) -> u32 {
    let known = (1_u32..).zip(scopes.iter()).find(|(_, scope)| scope.parent.0 == parent && scope.name == name);
    if let Some((number, _)) = known {
        return number;
    }
    scopes.push(ScopeDefOwned {
        parent: UNib32(parent),
        name: name.to_owned(),
        kind: String::new(),
    });
    u32::try_from(scopes.len()).expect("a bank of a capture has few scopes")
}

/// How many rows the digital lane of `def` has: the channels of a series of bits, or the signals of a bank in which each is one
/// wire at the top. `None` for a track whose lane shows no such rows: one of another kind, and a bank with scopes, buses or
/// more than [BANK_ROWS_MAX] signals, each of which gets a lane of its own.
#[must_use]
pub fn rows_of(def: &TrackDefOwned) -> Option<Count<Channel, u16>> {
    let rows = match (&def.kind, &def.items) {
        (TrackKindOwned::Series(grid), ItemsOwned::Numbers { element, .. }) if *element == ElementDesc::of(Element::Bool) => {
            u16::try_from(grid.channels.0).ok()?
        }
        (TrackKindOwned::Levels(bank), _) if bank.scopes.is_empty() && bank.signals.iter().all(|signal| signal.width.0 == 1) => {
            u16::try_from(bank.signals.len()).ok().filter(|rows| *rows <= BANK_ROWS_MAX.get())?
        }
        _ => return None,
    };
    Some(Count::new(rows))
}

/// The names of the rows of the digital lane of `def`, as a bank gives them to its signals: a file that was read does. Empty for
/// a row without one; none at all for a track whose lane shows no such rows, and for a series of bits.
#[must_use]
pub fn row_names_of(def: &TrackDefOwned) -> Vec<String> {
    let (TrackKindOwned::Levels(bank), Some(rows)) = (&def.kind, rows_of(def)) else {
        return Vec::new();
    };
    let mut names = vec![String::new(); usize::from(rows.get())];
    for name in &bank.names {
        let row = usize::try_from(name.signal.0).ok().and_then(|row| names.get_mut(row));
        // a signal goes by the first of its names
        if let Some(row) = row.filter(|row| row.is_empty()) {
            row.clone_from(&name.name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: NonZeroU16 = NonZeroU16::MIN;

    fn bank(signals: &[BankSignalShape<'_>]) -> TrackDefOwned {
        let shape = BankTrack { label: "bank", dimensions: &[], signals, early: Ticks(0) };
        shape.def((1, 1))
    }

    fn signal<'a>(scope: &'a [&'a str], name: &'a str, width: NonZeroU16) -> BankSignalShape<'a> {
        BankSignalShape { scope, name, width, levels: SignalLevels::Two }
    }

    #[test]
    fn a_bank_of_single_wires_has_a_row_for_each_and_one_of_scopes_has_none() {
        let rows = |signals: &[BankSignalShape<'_>]| rows_of(&bank(signals)).map(Count::get);
        assert_eq!(rows(&[signal(&[], "cs", ONE), signal(&[], "", ONE)]), Some(2));
        assert_eq!(rows(&[signal(&["top"], "cs", ONE)]), None, "its lanes are in the group of the scope");
        assert_eq!(rows(&[signal(&[], "data", NonZeroU16::new(8).expect("not 0"))]), None, "a bus is no row");
        let most = usize::from(BANK_ROWS_MAX.get());
        assert_eq!(rows(&vec![signal(&[], "", ONE); most + 1]), None, "too many for one lane");
    }

    #[test]
    fn the_rows_of_a_bank_go_by_the_names_of_its_signals() {
        let names = |signals: &[BankSignalShape<'_>]| row_names_of(&bank(signals));
        assert_eq!(names(&[signal(&[], "cs", ONE), signal(&[], "", ONE), signal(&[], "clk", ONE)]), ["cs", "", "clk"]);
        assert_eq!(names(&[signal(&["top"], "cs", ONE)]), [""; 0], "it has no rows");
    }

    #[test]
    fn a_scope_is_defined_once_and_named_by_its_place() {
        let def = bank(&[signal(&["top", "cpu"], "clk", ONE), signal(&["top", "ram"], "clk", ONE)]);
        let TrackKindOwned::Levels(levels) = &def.kind else {
            panic!("a bank");
        };
        let scopes: Vec<(u32, &str)> = levels.scopes.iter().map(|scope| (scope.parent.0, scope.name.as_str())).collect();
        assert_eq!(scopes, [(0, "top"), (1, "cpu"), (1, "ram")]);
        assert_eq!(levels.names.iter().map(|name| name.scope.0).collect::<Vec<_>>(), [2, 3]);
    }
}

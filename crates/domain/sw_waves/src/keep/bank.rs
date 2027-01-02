//! The bank of a file: its definition, and the changes of its signals until they are written.

use crate::Levels;
use crate::levels::PLANES;
use crate::signals::{Kind, Name, Signals};
use eventfull_reader_module::signal::{Levels as LevelsRef, Strength};
use eventfull_time::Tick;
use std::collections::BTreeMap;
use ww_api::prelude::UNib32;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};
use ww_tape::TrackNum;
use ww_tape::bank::{LevelsDefOwned, SignalDefOwned, SignalLevels, SignalNameOwned};

/// A change that waits. Its planes lie in the words of [LevelChanges], first `value`.
#[derive(Debug, Clone, Copy)]
struct Change {
    signal: u32,
    at: Tick,
    /// The words of a plane.
    words: Count<Item, u32>,
    /// Whether the plane `other` follows.
    has_other: bool,
    /// Whether the planes `weak` and `special` follow.
    has_strength: bool,
}

/// Changes of the signals of a bank, in the order of the file.
#[derive(Debug, Default)]
pub struct LevelChanges {
    changes: Vec<Change>,
    words: Vec<u64>,
}

/// The next `len` words of `rest`.
fn plane<'w>(rest: &mut &'w [u64], len: usize) -> &'w [u64] {
    let (plane, after) = rest.split_at(len);
    *rest = after;
    plane
}

impl LevelChanges {
    /// Adds that `signal` has `levels` from `at` on.
    fn push(&mut self, signal: u32, at: Tick, levels: &Levels) {
        let words = levels.width().get().div_ceil(u64::BITS);
        let [value, other, weak, special] = levels.words();
        let change = Change {
            signal,
            at,
            words: Count::new(words),
            has_other: other.is_some(),
            has_strength: weak.is_some() || special.is_some(),
        };
        let is_kept = [true, change.has_other, change.has_strength, change.has_strength];
        let planes: [_; PLANES] = [value, other, weak, special];
        for (plane, _) in planes.into_iter().zip(is_kept).filter(|(_, is_kept)| *is_kept) {
            match plane {
                Some(plane) => self.words.extend(plane),
                None => self.words.extend((0..words).map(|_| 0)),
            }
        }
        self.changes.push(change);
    }

    /// The bytes it holds.
    pub(super) fn held(&self) -> Bytes<u64> {
        Bytes::new((size_of_val(self.changes.as_slice()) + size_of_val(self.words.as_slice())) as u64)
    }

    /// How many there are.
    pub fn count(&self) -> Count<Item, u64> {
        Count::new(self.changes.len() as u64)
    }

    /// Each change: the number of the signal, from when on, and its levels.
    pub fn iter(&self) -> impl Iterator<Item = (u32, Tick, LevelsRef<'_>)> {
        let mut rest = self.words.as_slice();
        self.changes.iter().map(move |change| {
            let len = change.words.get() as usize;
            let value = plane(&mut rest, len);
            let other = change.has_other.then(|| plane(&mut rest, len));
            let strength = change.has_strength.then(|| {
                let weak = plane(&mut rest, len);
                Strength { weak, special: plane(&mut rest, len) }
            });
            (change.signal, change.at, LevelsRef { value, other, strength })
        })
    }
}

/// A bank while the file is read.
#[derive(Debug)]
pub(super) struct Bank {
    /// Its track.
    pub(super) number: TrackNum,
    waiting: LevelChanges,
    /// The time the file is at; `None` before the first change.
    now: Option<Tick>,
}

impl Bank {
    /// The bank on the track `number`, without changes.
    pub(super) fn new(number: TrackNum) -> Self {
        Self { number, waiting: LevelChanges::default(), now: None }
    }

    /// Takes that `signal` has `levels` from `at` on, and says how many bytes that is.
    pub(super) fn change(&mut self, signal: u32, at: Nanos<i64>, levels: &Levels) -> Bytes<u64> {
        let before = self.waiting.held();
        self.waiting.push(signal, Tick(at.get()), levels);
        self.now = Some(Tick(at.get()));
        Bytes::new(self.waiting.held().get() - before.get())
    }

    /// The file ends at `at`.
    pub(super) fn end(&mut self, at: Nanos<i64>) {
        self.now = Some(Tick(at.get()));
    }

    /// The time the file is at.
    pub(super) fn now(&self) -> Option<Tick> {
        self.now
    }

    /// Takes the changes that wait.
    pub(super) fn take(&mut self) -> LevelChanges {
        core::mem::take(&mut self.waiting)
    }
}

/// The definition of the bank of `signals`, whose `numbers` in it are by their places; `None` for one that is not in it.
///
/// A name has the numbers of its bits as the file writes them: `bus[8:0]`.
pub(super) fn shape(signals: &Signals, numbers: &[Option<u32>]) -> LevelsDefOwned {
    let number = |place: usize| numbers.get(place).copied().flatten();
    let taken = || signals.taken().iter().enumerate().filter_map(move |(place, signal)| Some((number(place)?, signal)));
    let first = taken().map(|(number, signal)| (number, &signal.name));
    // a signal goes by the first of its names, so the further ones come behind
    let further = signals.further_names().iter().filter_map(|twin| Some((number(twin.signal)?, &twin.name)));
    let names: Vec<(u32, &Name)> = first.chain(further).collect();
    let (scopes, scope_numbers) = signals.scopes.defined(names.iter().filter_map(|(_, name)| name.scope));
    let defined = taken().filter_map(|(_, signal)| match signal.kind {
        Kind::Levels(width) => Some(SignalDefOwned {
            width: UNib32(width.get()),
            levels: SignalLevels::Nine,
            type_name: signal.type_name.clone(),
            value_names: UNib32(0),
        }),
        Kind::Number | Kind::Text | Kind::Event => None,
    });
    LevelsDefOwned {
        signals: defined.collect(),
        names: names.into_iter().map(|(signal, name)| named(signal, name, &scope_numbers)).collect(),
        scopes,
        value_names: vec![],
        early: 0,
    }
}

/// The `name` of the signal number `signal` in a bank whose scopes have `numbers` by their places.
fn named(signal: u32, name: &Name, numbers: &BTreeMap<usize, u32>) -> SignalNameOwned {
    let scope = name.scope.and_then(|place| numbers.get(&place)).copied().unwrap_or(0);
    SignalNameOwned {
        signal: UNib32(signal),
        scope: UNib32(scope),
        name: name.own.clone(),
        range: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Bank, LevelsRef, Strength, Tick, TrackNum};
    use crate::Levels;
    use sw_items::wave::WaveWidth;
    use ww_si::Nanos;

    fn levels(digits: &str) -> Levels {
        let width = WaveWidth::new(u32::try_from(digits.len()).expect("a width"));
        Levels::of(digits.as_bytes(), width).expect("levels").0
    }

    #[test]
    fn changes_come_back_with_the_planes_they_have() {
        let mut bank = Bank::new(TrackNum::new(1));
        let wide = format!("1{}", "0".repeat(64));
        let changes = [(0, 0, "0"), (1, 0, "x1"), (2, 5, wide.as_str()), (1, 9, "-H")];
        let added: u64 = changes
            .iter()
            .map(|(signal, at, digits)| bank.change(*signal, Nanos::new(*at), &levels(digits)).get())
            .sum();
        bank.end(Nanos::new(20));
        assert_eq!(bank.now(), Some(Tick(20)));
        let taken = bank.take();
        assert_eq!((taken.held().get(), bank.take().count().get()), (added, 0));
        let of = |value, other, strength| LevelsRef { value, other, strength };
        let strength = Strength { weak: &[0b11], special: &[0b10] };
        let told = [
            (0, Tick(0), of(&[0], None, None)),
            (1, Tick(0), of(&[0b11], Some(&[0b10]), None)),
            (2, Tick(5), of(&[0, 1], None, None)),
            (1, Tick(9), of(&[0b11], Some(&[0b10]), Some(strength))),
        ];
        assert!(taken.iter().eq(told), "{taken:?}");
    }
}

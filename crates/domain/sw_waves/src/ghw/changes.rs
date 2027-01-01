//! The values of a file: all of them at a time, then the changes from one time to the next.

use super::head::{Head, Layout};
use super::names::code;
use super::texts::Texts;
use super::types::{Form, Types, Written};
use super::{FILLER, Order};
use crate::Levels;
use crate::bytes::{Cursor, Fault, Feed};
use crate::counts::{Counts, Pause};
use crate::keep::{Keep, Value};
use crate::signals::{Signals, count};
use crate::time::Times;
use sw_items::wave::WaveWidth;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The letter of a level before the file says one: never set.
const UNSET: u8 = b'U';

/// What is read next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Section,
    /// The value of the number at this place, of a section with all values.
    All(usize),
    /// The next change, behind this many numbers that are passed.
    Change(usize),
    /// How much later the next changes are.
    Later,
    /// Nothing: the values end.
    End,
}

/// A value as the file has it.
#[derive(Debug, Clone, Copy)]
enum Said {
    Literal(u8),
    Whole(i64),
    Real(f64),
}

/// A signal that is taken in.
#[derive(Debug)]
struct Row {
    /// Its place among the signals taken in.
    signal: usize,
    /// The place of the type of its scalars.
    scalar: usize,
    /// The letters of its levels, the highest bit first.
    digits: Vec<u8>,
    /// Its value where it has no levels.
    value: Option<Value>,
    /// Whether it changed at the time that holds.
    is_changed: bool,
}

/// What became of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    Changed,
    /// It is a real number without a value.
    NotFinite,
    /// Its type has no such value.
    Damaged,
}

impl Row {
    /// Takes the value `said` for the scalar at the place `digit`.
    fn take(&mut self, (digit, said): (usize, Said), (types, texts): (&Types, &Texts)) -> Taken {
        let value = match (said, types.get(self.scalar).map(|ty| &ty.form)) {
            (Said::Literal(place), Some(Form::Enum { levels: Some(letters), .. })) => {
                let letter = letters.get(usize::from(place));
                let Some((letter, digit)) = letter.zip(self.digits.get_mut(digit)) else {
                    return Taken::Damaged;
                };
                *digit = *letter;
                return Taken::Changed;
            }
            (Said::Literal(place), Some(Form::Enum { literals, .. })) => {
                let Some(literal) = literals.get(usize::from(place)) else {
                    return Taken::Damaged;
                };
                Value::Text(texts.get(*literal).to_owned())
            }
            (Said::Literal(_), _) => return Taken::Damaged,
            (Said::Whole(number), _) => Value::Number(number as f64),
            (Said::Real(number), _) if number.is_finite() => Value::Number(number),
            (Said::Real(_), _) => return Taken::NotFinite,
        };
        self.value = Some(value);
        Taken::Changed
    }
}

/// A scalar of a signal that is taken in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    number: u32,
    /// The place of its signal in [State::rows].
    row: usize,
    /// Its place among the letters.
    digit: usize,
}

/// Reads the values.
#[derive(Debug)]
pub struct Changes {
    feed: Feed,
    is_last: bool,
    state: State,
}

/// Where the reading stands.
#[derive(Debug)]
struct State {
    next: Next,
    order: Order,
    texts: Texts,
    types: Types,
    signals: Signals,
    /// Each number and how its value is written. The file names a number by its place here.
    numbers: Vec<(u32, Written)>,
    rows: Vec<Row>,
    /// The scalars of the rows, by their numbers.
    targets: Vec<Target>,
    /// The rows that changed at the time that holds.
    changed: Vec<usize>,
    /// The time as the file counts it, which may be one that is not gone to.
    count: Count<Item, u64>,
    times: Times,
    counts: Counts,
}

impl Changes {
    /// Reads what follows the definitions `head`.
    pub fn new(head: Head) -> Self {
        let (at, step) = (head.at(), head.step());
        let Layout { order, texts, types, signals, shown, numbers } = head.into_layout();
        let (mut rows, mut targets) = (Vec::new(), Vec::new());
        for (place, shown) in (0..).zip(shown) {
            let Some((signal, _)) = signals.find(&code(place)) else { continue };
            let row = rows.len();
            targets.extend(shown.numbers.iter().enumerate().map(|(digit, number)| Target { number: *number, row, digit }));
            let digits = vec![UNSET; shown.numbers.len()];
            rows.push(Row {
                signal,
                scalar: shown.scalar,
                digits,
                value: None,
                is_changed: false,
            });
        }
        targets.sort_unstable();
        let state = State {
            next: Next::Section,
            order,
            texts,
            types,
            signals,
            numbers,
            rows,
            targets,
            changed: Vec::new(),
            count: Count::new(0),
            times: Times::new(step),
            counts: Counts::default(),
        };
        Self { feed: Feed::from(at), is_last: false, state }
    }

    /// Takes the next `piece` of the file, the last one where `is_last`, once [Self::read] wants it.
    pub fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        self.is_last = is_last;
        self.feed.add(piece);
    }

    /// Reads the piece and hands the value that each signal has at the end of an instant to `keep`, until that is full or the
    /// piece is read.
    pub fn read(&mut self, keep: &mut impl Keep) -> Pause {
        while self.state.next != Next::End && !self.state.counts.is_over() {
            if keep.is_full() {
                return Pause::Full;
            }
            let mut cursor = Cursor::new(self.feed.rest());
            match self.state.read(&mut cursor, keep) {
                Ok(()) => {
                    let read = cursor.at();
                    self.feed.pass(read);
                    continue;
                }
                Err(Fault::Short) if !self.is_last => return Pause::Piece,
                // a simulation that was stopped leaves no table of the sections behind them
                Err(Fault::Short) if self.state.next == Next::Section && self.feed.rest().is_empty() => break,
                Err(Fault::Short) => self.state.counts.is_cut = true,
                Err(Fault::Damaged) => self.state.counts.is_broken = true,
            }
            // some bits of an instant alone make a value that no signal had
            self.state.drop_changes();
            break;
        }
        self.state.next = Next::End;
        self.state.settle(keep);
        keep.end(self.state.times.now());
        Pause::End
    }

    /// How much of the file is read.
    pub fn at(&self) -> Bytes<u64> {
        self.feed.at()
    }

    /// What was not as it should be so far.
    pub fn counts(&self) -> &Counts {
        &self.state.counts
    }

    /// The signals of the file.
    pub fn signals(&self) -> &Signals {
        &self.state.signals
    }
}

impl State {
    /// Reads the next thing.
    fn read(&mut self, cursor: &mut Cursor<'_>, keep: &mut impl Keep) -> Result<(), Fault> {
        self.next = match self.next {
            Next::Section => self.section(cursor, keep)?,
            // the values end with the numbers
            Next::All(place) if place >= self.numbers.len() => Next::Section,
            Next::All(place) => {
                self.value(cursor, place)?;
                Next::All(place + 1)
            }
            Next::Change(passed) => self.change(cursor, passed)?,
            Next::Later => self.later(cursor, keep)?,
            Next::End => Next::End,
        };
        Ok(())
    }

    /// Reads the value of the number at `place`.
    fn value(&mut self, cursor: &mut Cursor<'_>, place: usize) -> Result<(), Fault> {
        let (number, written) = self.numbers.get(place).copied().ok_or(Fault::Damaged)?;
        let said = self.said(cursor, written)?;
        self.take(number, said);
        Ok(())
    }

    /// Reads the next change of an instant, which says how many numbers it stands behind the one before, which is the last of
    /// `passed` numbers. One that stands behind none ends the instant.
    fn change(&mut self, cursor: &mut Cursor<'_>, passed: usize) -> Result<Next, Fault> {
        let more = cursor.length()?;
        if more == 0 {
            return Ok(Next::Later);
        }
        let passed = passed.checked_add(more).ok_or(Fault::Damaged)?;
        self.value(cursor, passed - 1)?;
        Ok(Next::Change(passed))
    }

    /// Reads how much later the next changes are, and goes there. A number below zero ends the changes.
    fn later(&mut self, cursor: &mut Cursor<'_>, keep: &mut impl Keep) -> Result<Next, Fault> {
        let Ok(more) = u64::try_from(cursor.signed()?) else {
            return Ok(Next::Section);
        };
        self.go(self.count.get().saturating_add(more), keep);
        Ok(Next::Change(0))
    }

    /// Reads the beginning of a section.
    fn section(&mut self, cursor: &mut Cursor<'_>, keep: &mut impl Keep) -> Result<Next, Fault> {
        let next = match &cursor.array::<4>()? {
            b"SNP\0" => {
                // four bytes that say nothing
                cursor.take(FILLER)?;
                Next::All(0)
            }
            b"CYC\0" => Next::Change(0),
            b"ESN\0" | b"ECY\0" => return Ok(Next::Section),
            b"DIR\0" | b"TAI\0" => return Ok(Next::End),
            _ => return Err(Fault::Damaged),
        };
        let time = self.order.time(cursor)?;
        self.go(time, keep);
        Ok(next)
    }

    /// Goes to the `time` of the file, once the instant that holds is over.
    fn go(&mut self, time: u64, keep: &mut impl Keep) {
        let count = Count::new(time);
        if count != self.count {
            self.settle(keep);
        }
        self.count = count;
        if let Err(stop) = self.times.go(count) {
            self.counts.stopped(stop);
        }
    }

    /// The value that comes next and is `written` so.
    fn said(&self, cursor: &mut Cursor<'_>, written: Written) -> Result<Said, Fault> {
        Ok(match written {
            Written::Literal => Said::Literal(cursor.byte()?),
            Written::Whole => Said::Whole(cursor.signed()?),
            Written::Real => Said::Real(self.order.real(cursor)?),
        })
    }

    /// Takes that `number` has the value `said` now.
    fn take(&mut self, number: u32, said: Said) {
        let first = self.targets.partition_point(|target| target.number < number);
        let targets = self.targets.get(first..).unwrap_or_default();
        let targets = targets.iter().take_while(|target| target.number == number);
        for target in targets {
            let Some(row) = self.rows.get_mut(target.row) else { continue };
            if let Said::Whole(number) = said
                && number as f64 as i128 != i128::from(number)
            {
                count(&mut self.counts.inexact);
            }
            match row.take((target.digit, said), (&self.types, &self.texts)) {
                Taken::Changed if !core::mem::replace(&mut row.is_changed, true) => self.changed.push(target.row),
                Taken::Changed => {}
                Taken::NotFinite => count(&mut self.counts.not_finite),
                Taken::Damaged => count(&mut self.counts.damaged),
            }
        }
    }

    /// Hands the value of each signal that changed to `keep`, as the instant that holds is over.
    fn settle(&mut self, keep: &mut impl Keep) {
        let now = self.times.now();
        for place in core::mem::take(&mut self.changed) {
            let Some(row) = self.rows.get_mut(place) else { continue };
            row.is_changed = false;
            let value = row.value.clone().or_else(|| {
                let width = WaveWidth::new(u32::try_from(row.digits.len()).ok()?);
                Levels::of(&row.digits, width).map(|(levels, _)| Value::Levels(levels))
            });
            if let Some(value) = value {
                keep.change(row.signal, now, &value);
            }
        }
    }

    /// Forgets what changed in the instant that holds.
    fn drop_changes(&mut self) {
        self.changed.clear();
    }
}

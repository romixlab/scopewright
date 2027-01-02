//! The scopes and signals of a file, and which numbers the scalars of each signal have.

use super::Order;
use super::head::{Halt, HeadError};
use super::parts::{Part, Parts};
use super::texts::Texts;
use super::types::{Form, Types, Written, text};
use crate::bytes::{Cursor, Fault};
use crate::names::name as short;
use crate::scopes::Scopes;
use crate::signals::{Defined, Signals, count};
use std::collections::{BTreeMap, BTreeSet};
use ww_si::Count;
use ww_si::units::Item;

/// Most scalars of all signals, one with two names counted twice.
const SCALARS_MAX: usize = 1 << 24;

/// What an entry is, as the file numbers it.
mod entry {
    pub const END: u8 = 0;
    pub const DESIGN: u8 = 1;
    pub const BLOCK: u8 = 3;
    pub const GENERATE_IF: u8 = 4;
    pub const GENERATE_FOR: u8 = 5;
    pub const INSTANCE: u8 = 6;
    pub const PACKAGE: u8 = 7;
    pub const PROCESS: u8 = 13;
    pub const GENERIC: u8 = 14;
    pub const LEAVE: u8 = 15;
    pub const SIGNAL: u8 = 16;
    pub const LINKAGE: u8 = 21;
}

/// The words for the kinds of signals, from [entry::SIGNAL] to [entry::LINKAGE]: a signal, and the modes of a port.
const SIGNAL_KINDS: [&str; 6] = ["signal", "in", "out", "inout", "buffer", "linkage"];

/// The word for a scope of this `kind`.
const fn scope_kind(kind: u8) -> &'static str {
    match kind {
        entry::DESIGN => "design",
        entry::BLOCK => "block",
        entry::GENERATE_IF | entry::GENERATE_FOR => "generate",
        entry::INSTANCE => "instance",
        entry::PACKAGE => "package",
        entry::GENERIC => "generic",
        _ => "scope",
    }
}

/// A signal whose numbers are read.
#[derive(Debug, Clone)]
struct Row {
    name: String,
    /// The word for what it is.
    type_name: &'static str,
    parts: Parts,
    /// The part that is read, and the numbers it has so far.
    part: Option<(Part, Vec<u32>)>,
}

/// A signal that is taken in: the place of the type of its scalars, and their numbers, the highest bit first.
#[derive(Debug, Clone)]
pub(super) struct Shown {
    pub(super) scalar: usize,
    pub(super) numbers: Vec<u32>,
}

/// The scopes and signals.
#[derive(Debug, Clone)]
pub(super) struct Names {
    pub(super) signals: Signals,
    /// The signals taken in. The code of each is its place here.
    pub(super) shown: Vec<Shown>,
    /// The codes by the numbers.
    codes: BTreeMap<Vec<u32>, u32>,
    /// Each number that a signal has and how its value is written. In order and each once, when the last entry is read.
    pub(super) numbers: Vec<(u32, Written)>,
    row: Option<Row>,
    /// Scopes left that were not entered.
    pub(super) damaged: Count<Item, u64>,
}

/// The code of the signal at `place` of [Names::shown].
pub(super) fn code(place: u32) -> [u8; 4] {
    place.to_be_bytes()
}

impl Names {
    /// None yet, of a file of which the scopes at the paths `picks` are taken in; all without a pick.
    pub(super) fn new(picks: BTreeSet<String>) -> Self {
        Self {
            signals: Signals::new(Scopes::new(picks)),
            shown: Vec::new(),
            codes: BTreeMap::new(),
            numbers: Vec::new(),
            row: None,
            damaged: Count::new(0),
        }
    }

    /// Reads the next entry, or the next number of a signal. Whether it was the last.
    pub(super) fn read(&mut self, cursor: &mut Cursor<'_>, order: Order, (types, texts): (&Types, &Texts)) -> Result<bool, Halt> {
        if self.row.is_some() {
            return self.number(cursor, (types, texts)).map(|()| false);
        }
        match cursor.byte()? {
            entry::END => return self.end().map(|()| true),
            entry::LEAVE => {
                if !self.signals.scopes.leave() {
                    count(&mut self.damaged);
                }
            }
            kind => self.entry(kind, cursor, (order, types, texts))?,
        }
        Ok(false)
    }

    /// Reads an entry of this `kind`, which has a name.
    fn entry(&mut self, kind: u8, cursor: &mut Cursor<'_>, (order, types, texts): (Order, &Types, &Texts)) -> Result<(), Halt> {
        match kind {
            entry::DESIGN | entry::BLOCK | entry::GENERATE_IF | entry::INSTANCE | entry::PACKAGE | entry::GENERIC => {
                let name = text(cursor, texts)?;
                self.signals.scopes.enter(scope_kind(kind), texts.get(name));
            }
            entry::GENERATE_FOR => self.enter_turn(cursor, (order, types, texts))?,
            // it holds no signals and has no end
            entry::PROCESS => drop(text(cursor, texts)?),
            entry::SIGNAL..=entry::LINKAGE => {
                let type_name = SIGNAL_KINDS.get(usize::from(kind - entry::SIGNAL)).ok_or(Fault::Damaged)?;
                self.begin(type_name, cursor, (types, texts))?;
            }
            _ => return Err(Fault::Damaged.into()),
        }
        Ok(())
    }

    /// Reads the name of a turn of a `for ... generate` and its place in the loop, and enters it.
    fn enter_turn(&mut self, cursor: &mut Cursor<'_>, (order, types, texts): (Order, &Types, &Texts)) -> Result<(), Halt> {
        let name = text(cursor, texts)?;
        let place = place(cursor, order, (types, texts))?;
        self.signals
            .scopes
            .enter(scope_kind(entry::GENERATE_FOR), &short(&format!("{}({place})", texts.get(name))));
        Ok(())
    }

    /// Reads the name of a signal and its type, which is a `type_name`. Its numbers come next.
    fn begin(&mut self, type_name: &'static str, cursor: &mut Cursor<'_>, (types, texts): (&Types, &Texts)) -> Result<(), Halt> {
        let name = text(cursor, texts)?;
        let ty = types.find(cursor)?;
        let scalars = types.get(ty).and_then(|ty| ty.parts).ok_or(Fault::Damaged)?;
        let free = SCALARS_MAX.saturating_sub(self.numbers.len()) as u64;
        if scalars > free {
            return Err(Halt::Error(HeadError::TooMany("bits and numbers of signals", SCALARS_MAX as u64)));
        }
        if scalars > 0 {
            self.row = Some(Row {
                name: texts.get(name).to_owned(),
                type_name,
                parts: Parts::of(ty),
                part: None,
            });
        }
        Ok(())
    }

    /// Reads the next number of the signal that is begun, or ends it.
    fn number(&mut self, cursor: &mut Cursor<'_>, (types, texts): (&Types, &Texts)) -> Result<(), Halt> {
        let Some(row) = &mut self.row else { return Ok(()) };
        if row.part.is_none() {
            row.part = row.parts.next(types, texts).map(|part| (part, Vec::new()));
        }
        let Some((part, numbers)) = &mut row.part else {
            self.row = None;
            return Ok(());
        };
        let number = u32::try_from(cursor.varint()?).ok().filter(|number| *number > 0);
        let number = number.ok_or(Fault::Damaged)?;
        let written = written(types, part.scalar).ok_or(Fault::Damaged)?;
        numbers.push(number);
        self.numbers.push((number, written));
        if numbers.len() as u64 == part.scalars {
            let (part, numbers) = (part.clone(), core::mem::take(numbers));
            let name = short(&format!("{}{}", row.name, part.name));
            let type_name = row.type_name;
            row.part = None;
            self.show((&name, type_name), Shown { scalar: part.scalar, numbers }, types);
        }
        Ok(())
    }

    /// Takes the part `shown`, called `name`, as a signal that is a `type_name`.
    fn show(&mut self, (name, type_name): (&str, &str), shown: Shown, types: &Types) {
        let key = key(&shown.numbers);
        let known = self.codes.get(&key).copied();
        let Ok(next) = u32::try_from(self.shown.len()) else { return };
        let code = code(known.unwrap_or(next));
        let kind = match types.get(shown.scalar).map(|ty| &ty.form) {
            Some(Form::Enum { levels: Some(_), .. }) => "wire",
            Some(Form::Enum { .. }) => "string",
            _ => "real",
        };
        let width = shown.numbers.len().to_string();
        self.signals.define(Defined { kind, type_name, width: &width, code: &code, name });
        if known.is_none() && self.signals.find(&code).is_some() {
            self.codes.insert(key, next);
            self.shown.push(shown);
        }
    }

    /// Ends the entries: puts the numbers in order.
    fn end(&mut self) -> Result<(), Halt> {
        self.codes.clear();
        self.numbers.sort_unstable();
        self.numbers.dedup();
        let is_double = |pair: &[(u32, Written)]| matches!(pair, [(first, _), (second, _)] if first == second);
        if self.numbers.windows(2).any(is_double) {
            // two signals say different things of one value
            return Err(Fault::Damaged.into());
        }
        Ok(())
    }
}

/// How the values of the type at `scalar` are written.
fn written(types: &Types, scalar: usize) -> Option<Written> {
    match types.get(scalar)?.form {
        Form::Enum { .. } => Some(Written::Literal),
        Form::Whole => Some(Written::Whole),
        Form::Real => Some(Written::Real),
        Form::Open { .. } | Form::Array { .. } | Form::Record { .. } => None,
    }
}

/// What tells the signals with `numbers` from all others, short for those that follow each other.
fn key(numbers: &[u32]) -> Vec<u32> {
    let follows = |pair: &[u32]| matches!(pair, [first, second] if first.checked_add(1) == Some(*second));
    match numbers {
        [first, .., last] if numbers.windows(2).all(follows) => vec![0, *first, *last],
        _ => core::iter::once(1).chain(numbers.iter().copied()).collect(),
    }
}

/// The value that tells a generated scope from the others of its name.
fn place(cursor: &mut Cursor<'_>, order: Order, (types, texts): (&Types, &Texts)) -> Result<String, Halt> {
    let ty = types.find(cursor)?;
    match types.get(ty).map(|ty| &ty.form) {
        Some(Form::Enum { literals, .. }) => {
            let literal = literals.get(usize::from(cursor.byte()?)).ok_or(Fault::Damaged)?;
            Ok(texts.get(*literal).to_owned())
        }
        Some(Form::Whole) => Ok(cursor.signed()?.to_string()),
        Some(Form::Real) => Ok(order.real(cursor)?.to_string()),
        _ => Err(Fault::Damaged.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn numbers_that_follow_each_other_have_a_short_key() {
        assert_eq!(key(&[4, 5, 6, 7]), [0, 4, 7]);
        assert_eq!(key(&[4]), [1, 4]);
        assert_eq!(key(&[4, 6]), [1, 4, 6]);
        assert_ne!(key(&[0, 4, 7]), key(&[4, 5, 6, 7]));
        assert_eq!(key(&[u32::MAX, 0]), [1, u32::MAX, 0]);
    }
}

//! What comes before the values of a file: its texts, types, scopes and signals.

use super::names::{Names, Shown};
use super::texts::Texts;
use super::types::{Types, Written};
use super::{FILLER, MAGIC, Order};
use crate::bytes::{Cursor, Fault, Feed};
use crate::signals::Signals;
use crate::time::Step;
use core::fmt;
use std::collections::BTreeSet;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The version of the format that is the newest known.
const VERSION_MAX: u8 = 1;
/// Most bytes that one thing of the file may have: a type with all its literals or fields.
const THING_MAX: Bytes<u32> = Bytes::new(4 << 20);
/// The exponent of the step: every file counts femtoseconds.
const STEP: i8 = -15;

/// Why the definitions do not read. Each is a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadError {
    /// It does not begin as such a file.
    Other,
    /// It has a version that is not known.
    Version(u8),
    /// The file ends before they do.
    Cut,
    /// Something in them cannot be.
    Damaged,
    /// A type of a kind that is not known.
    Kind(u8),
    /// It has more of something than is read at once: what, and how many.
    TooMany(&'static str, u64),
}

impl fmt::Display for HeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Other => f.write_str("The file does not begin as GHW files do."),
            Self::Version(version) => write!(f, "The file has version {version} of GHW, and the newest that is read is {VERSION_MAX}."),
            Self::Cut => f.write_str("The file ends before its definitions do, so it holds no changes."),
            Self::Damaged => f.write_str("The definitions of the file are damaged."),
            Self::Kind(kind) => write!(f, "The file has a type of the kind {kind}, which is not known."),
            Self::TooMany(what, most) => write!(f, "The file has too many {what}: at most {most} are read."),
        }
    }
}

impl core::error::Error for HeadError {}

/// Why a thing of the definitions does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Halt {
    /// The piece ends before it does.
    Short,
    /// It never will.
    Error(HeadError),
}

impl From<Fault> for Halt {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Short => Self::Short,
            Fault::Damaged => Self::Error(HeadError::Damaged),
        }
    }
}

/// What is read next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Magic,
    Section,
    /// So many texts.
    Texts(u32),
    /// So many types.
    Types(u32),
    /// The numbers of types that every program knows.
    KnownTypes,
    Names,
    /// Nothing: the values begin.
    Values,
}

/// Reads the definitions.
#[derive(Debug, Clone)]
pub struct Head {
    feed: Feed,
    state: State,
    /// The step that the tracks count in, once [Self::settle] has it.
    grain: Step,
}

/// Where the reading stands.
#[derive(Debug, Clone)]
struct State {
    next: Next,
    order: Order,
    version: u8,
    texts: Texts,
    types: Types,
    names: Names,
}

/// What the values need of the definitions.
#[derive(Debug)]
pub(super) struct Layout {
    pub(super) order: Order,
    pub(super) texts: Texts,
    pub(super) types: Types,
    pub(super) signals: Signals,
    pub(super) shown: Vec<Shown>,
    pub(super) numbers: Vec<(u32, Written)>,
}

impl Head {
    /// Begins at the start of a file, of which the scopes at the paths `picks` are taken in; all without a pick.
    pub fn new(picks: BTreeSet<String>) -> Self {
        let state = State {
            next: Next::Magic,
            order: Order::default(),
            version: 0,
            texts: Texts::default(),
            types: Types::default(),
            names: Names::new(picks),
        };
        Self { feed: Feed::default(), state, grain: step() }
    }

    /// Reads the next `piece` of the file, the last one where `is_last`. Whether the definitions are whole; then it takes no
    /// more.
    ///
    /// # Errors
    ///
    /// [HeadError] where the definitions do not read to their end.
    pub fn feed(&mut self, piece: Vec<u8>, is_last: bool) -> Result<bool, HeadError> {
        self.feed.add(piece);
        while self.state.next != Next::Values {
            let mut cursor = Cursor::new(self.feed.rest());
            match self.state.read(&mut cursor) {
                Ok(()) => {
                    let read = cursor.at();
                    self.feed.pass(read);
                }
                Err(Halt::Error(error)) => return Err(error),
                Err(Halt::Short) if is_last => {
                    // a file may end behind a section, and then it has no values
                    let is_whole = self.state.next == Next::Section && self.feed.rest().is_empty();
                    return if is_whole { Ok(true) } else { Err(HeadError::Cut) };
                }
                Err(Halt::Short) if self.feed.rest().len() > THING_MAX.get() as usize => {
                    return Err(HeadError::TooMany("bytes of a type", u64::from(THING_MAX.get())));
                }
                Err(Halt::Short) => return Ok(false),
            }
        }
        Ok(true)
    }

    /// The step of the times: a femtosecond.
    pub fn step(&self) -> Step {
        step()
    }

    /// The step that the tracks count in: the nanosecond where no change lies between two, else a femtosecond.
    pub fn grain(&self) -> Step {
        self.grain
    }

    /// Says whether a change lies between two nanoseconds, which the definitions do not. Then each signal is a track of its
    /// own, as no bank keeps such a time.
    pub fn settle(&mut self, is_fine: bool) {
        self.grain = if is_fine { step() } else { Step::default() };
        self.state.names.signals.settle(self.grain);
    }

    /// The signals that the file defines.
    pub fn signals(&self) -> &Signals {
        &self.state.names.signals
    }

    /// Where the definitions end in the file.
    pub fn at(&self) -> Bytes<u64> {
        self.feed.at()
    }

    /// How many places in the definitions are damaged and passed over.
    pub fn damaged(&self) -> Count<Item, u64> {
        self.state.names.damaged
    }

    /// What the reading of the values needs.
    pub(super) fn into_layout(self) -> Layout {
        let State { order, texts, types, names, .. } = self.state;
        let Names { signals, shown, numbers, .. } = names;
        Layout { order, texts, types, signals, shown, numbers }
    }
}

/// The step of every file: a femtosecond.
fn step() -> Step {
    Step::of_exponent(STEP).expect("a femtosecond is a step")
}

impl State {
    /// Reads the next thing.
    fn read(&mut self, cursor: &mut Cursor<'_>) -> Result<(), Halt> {
        let next = match self.next {
            Next::Magic => self.magic(cursor),
            Next::Section => self.section(cursor),
            Next::Texts(left) => self.text(cursor, left),
            Next::Types(left) => self.type_of_list(cursor, left),
            Next::KnownTypes => known_type(cursor).map_err(Halt::from),
            Next::Names => self.name(cursor),
            Next::Values => Ok(Next::Values),
        };
        self.next = next?;
        Ok(())
    }

    /// Reads the next of the texts, of which so many are `left`. The list ends with its section, whose end has letters of its own.
    fn text(&mut self, cursor: &mut Cursor<'_>, left: u32) -> Result<Next, Halt> {
        let Some(left) = left.checked_sub(1) else {
            return Ok(Next::Section);
        };
        self.texts.read(cursor)?;
        Ok(Next::Texts(left))
    }

    /// Reads the next of the types, of which so many are `left`, or the byte behind the last one.
    fn type_of_list(&mut self, cursor: &mut Cursor<'_>, left: u32) -> Result<Next, Halt> {
        let Some(left) = left.checked_sub(1) else {
            return match cursor.byte()? {
                0 => Ok(Next::Section),
                _ => Err(Fault::Damaged.into()),
            };
        };
        self.types.read(cursor, (self.order, self.version), &self.texts)?;
        Ok(Next::Types(left))
    }

    /// Reads the next scope or signal, or the next number of a signal.
    fn name(&mut self, cursor: &mut Cursor<'_>) -> Result<Next, Halt> {
        let is_last = self.names.read(cursor, self.order, (&self.types, &self.texts))?;
        Ok(if is_last { Next::Section } else { Next::Names })
    }

    /// Reads the first bytes: the name of the format, its version, and how numbers are written.
    fn magic(&mut self, cursor: &mut Cursor<'_>) -> Result<Next, Halt> {
        if cursor.take(Bytes::new(MAGIC.len() as u64))? != MAGIC {
            return Err(Halt::Error(HeadError::Other));
        }
        let [length, _, version, order, _, _, _] = cursor.array()?;
        if version > VERSION_MAX {
            return Err(Halt::Error(HeadError::Version(version)));
        }
        self.order = match order {
            1 => Order::Little,
            2 => Order::Big,
            _ => return Err(Fault::Damaged.into()),
        };
        self.version = version;
        // the length of what was just read
        if usize::from(length) != MAGIC.len() + 7 {
            return Err(Fault::Damaged.into());
        }
        Ok(Next::Section)
    }

    /// Reads the beginning of a section. That of the first values stays, as do all behind it.
    fn section(&mut self, cursor: &mut Cursor<'_>) -> Result<Next, Halt> {
        let begin = cursor.clone().array::<4>()?;
        if matches!(&begin, b"SNP\0" | b"CYC\0" | b"DIR\0" | b"TAI\0") {
            return Ok(Next::Values);
        }
        cursor.array::<4>()?;
        if matches!(&begin, b"EOS\0" | b"EOH\0") {
            return Ok(Next::Section);
        }
        cursor.take(FILLER)?;
        Ok(self.list(begin, cursor)?)
    }

    /// Reads how long the list is that the section with the name `begin` has.
    fn list(&self, begin: [u8; 4], cursor: &mut Cursor<'_>) -> Result<Next, Fault> {
        match &begin {
            b"STR\0" => {
                let texts = self.order.count(cursor)?;
                // and the bytes of all texts
                self.order.count(cursor)?;
                Ok(Next::Texts(texts))
            }
            b"TYP\0" => self.order.count(cursor).map(Next::Types),
            b"WKT\0" => Ok(Next::KnownTypes),
            b"HIE\0" => {
                // the scopes, the signals and the highest number, each of which shows as they are read
                (0..3).try_for_each(|_| self.order.count(cursor).map(drop))?;
                Ok(Next::Names)
            }
            _ => Err(Fault::Damaged),
        }
    }
}

/// Reads over a type that every program knows, or the end of their list. Levels are known by their letters, so it says nothing
/// new.
fn known_type(cursor: &mut Cursor<'_>) -> Result<Next, Fault> {
    if cursor.byte()? == 0 {
        return Ok(Next::Section);
    }
    cursor.varint()?;
    Ok(Next::KnownTypes)
}

#[cfg(test)]
mod tests {
    use super::{Head, HeadError};
    use std::collections::BTreeSet;

    fn read(bytes: &[u8]) -> Result<bool, HeadError> {
        Head::new(BTreeSet::new()).feed(bytes.to_vec(), true)
    }

    #[test]
    fn what_is_no_such_file_says_why() {
        let begin = |version: u8, order: u8| [&b"GHDLwave\n"[..], &[16, 0, version, order, 4, 1, 0]].concat();
        assert_eq!(read(&begin(1, 1)), Ok(true), "a file without anything");
        assert_eq!(read(&begin(2, 1)), Err(HeadError::Version(2)));
        assert_eq!(read(&begin(1, 3)), Err(HeadError::Damaged));
        assert_eq!(read(b"GHDLwave\n\x10"), Err(HeadError::Cut));
        assert_eq!(read(b"$timescale 1 ns $end"), Err(HeadError::Other));
        assert_eq!(
            read(&[begin(1, 2), b"STR\0\0\0\0\0\xff\xff\xff\xff\0\0\0\0".to_vec()].concat()),
            Err(HeadError::Damaged)
        );
    }

    #[test]
    fn a_count_makes_no_room_by_itself() {
        // thousands of millions of texts are said, and none is there
        let begin = b"GHDLwave\n\x10\0\x01\x01\x04\x01\0STR\0\0\0\0\0\xff\xff\xff\x7f\0\0\0\0";
        assert_eq!(read(begin), Err(HeadError::Cut));
    }
}

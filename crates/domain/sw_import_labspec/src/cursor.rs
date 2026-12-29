//! Bytes taken from the front, each part checked against what is left before it is read.

use exact_units::{Bytes, Count};

use crate::code_page::undecided;
use crate::{CodePage, LabspecError, Letters};

/// The most bytes a text has. The byte 255 would say that a longer length follows, which no known file has.
pub const TEXT_MAX: Bytes<u64> = Bytes::new(254);

exact_units::unit! {
    /// A count of items of a list in a file.
    pub struct ListItem = "item", base;
}

/// The most items a list has. The number 65535 would say that a longer length follows, which no known file has.
pub const LIST_LEN_MAX: Count<ListItem, u64> = Count::new(65_534);

/// The number of bytes in `bytes`.
pub(crate) fn size(bytes: &[u8]) -> Bytes<u64> {
    Bytes::new(bytes.len() as u64)
}

/// What is left of a file, or of the block entered.
pub(crate) struct Cursor<'a> {
    rest: &'a [u8],
    at: Bytes<u64>,
    page: CodePage,
    /// The bytes of the texts read that are another character in the other code page
    pub(crate) undecided: Bytes<u64>,
    /// What the letters of the texts read make in either code page
    pub(crate) letters: Letters,
}

/// What follows the block a [Cursor] is in.
pub(crate) struct Behind<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    pub(crate) fn new(file: &'a [u8], page: CodePage) -> Self {
        Self {
            rest: file,
            at: Bytes::new(0),
            page,
            undecided: Bytes::new(0),
            letters: Letters::default(),
        }
    }

    /// Where in the file the next byte stands.
    pub(crate) fn at(&self) -> Bytes<u64> {
        self.at
    }

    pub(crate) fn rest(&self) -> &'a [u8] {
        self.rest
    }

    /// The next `len` bytes.
    pub(crate) fn take(&mut self, len: usize, what: &'static str) -> Result<&'a [u8], LabspecError> {
        let (taken, rest) = self.rest.split_at_checked(len).ok_or(self.short(len, what))?;
        self.rest = rest;
        self.at += size(taken);
        Ok(taken)
    }

    fn short(&self, needs: usize, what: &'static str) -> LabspecError {
        LabspecError::Short {
            at: self.at,
            what,
            needs: Bytes::new(needs as u64),
            left: size(self.rest),
        }
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], LabspecError> {
        let short = self.short(N, what);
        let (taken, rest) = self.rest.split_first_chunk::<N>().ok_or(short)?;
        self.rest = rest;
        self.at += size(taken);
        Ok(*taken)
    }

    pub(crate) fn u16(&mut self, what: &'static str) -> Result<u16, LabspecError> {
        self.array(what).map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self, what: &'static str) -> Result<u32, LabspecError> {
        self.array(what).map(u32::from_le_bytes)
    }

    pub(crate) fn f32(&mut self, what: &'static str) -> Result<f32, LabspecError> {
        self.array(what).map(f32::from_le_bytes)
    }

    /// A `u32` that has to be `all`, as in all known files; `shown` is that for a person.
    pub(crate) fn known_u32(&mut self, what: &'static str, all: u32, shown: &'static str) -> Result<(), LabspecError> {
        let at = self.at;
        self.u32(what).and_then(|met| known(at, what, met, all, shown))
    }

    /// A `u16` that has to be `all`, as in all known files; `shown` is that for a person.
    pub(crate) fn known_u16(&mut self, what: &'static str, all: u16, shown: &'static str) -> Result<(), LabspecError> {
        let at = self.at;
        self.u16(what).and_then(|met| known(at, what, met.into(), all.into(), shown))
    }

    /// A length in a `u32`, no longer than what is left.
    pub(crate) fn len(&mut self, what: &'static str) -> Result<usize, LabspecError> {
        let len = self.u32(what)? as usize;
        if len > self.rest.len() {
            Err(self.short(len, what))
        } else {
            Ok(len)
        }
    }

    /// A text.
    pub(crate) fn text(&mut self, what: &'static str) -> Result<String, LabspecError> {
        let at = self.at;
        let [len] = self.array(what)?;
        if u64::from(len) > TEXT_MAX.get() {
            return Err(LabspecError::Unseen {
                at,
                what,
                met: "a text of 255 bytes or more".to_owned(),
                known: "a shorter one",
            });
        }
        let bytes = self.take(usize::from(len), what)?;
        self.undecided += undecided(bytes);
        self.letters.text(bytes);
        Ok(self.page.text(bytes))
    }

    /// The length of a list whose items take `item` bytes at least, so no more are expected than can follow.
    pub(crate) fn list(&mut self, item: usize, what: &'static str) -> Result<usize, LabspecError> {
        let at = self.at;
        let len = usize::from(self.u16(what)?);
        if len as u64 > LIST_LEN_MAX.get() {
            return Err(LabspecError::Unseen {
                at,
                what,
                met: "a list of 65535 items or more".to_owned(),
                known: "a shorter one",
            });
        }
        if len * item > self.rest.len() {
            Err(self.short(len * item, what))
        } else {
            Ok(len)
        }
    }

    /// A list of texts.
    pub(crate) fn texts(&mut self, what: &'static str) -> Result<Vec<String>, LabspecError> {
        let len = self.list(1, what)?;
        let mut texts = Vec::with_capacity(len);
        for _ in 0..len {
            texts.push(self.text(what)?);
        }
        Ok(texts)
    }

    /// Goes into a block of `len` bytes: until [Self::leave], nothing behind it can be read.
    pub(crate) fn enter(&mut self, len: usize, what: &'static str) -> Result<Behind<'a>, LabspecError> {
        let (block, behind) = self.rest.split_at_checked(len).ok_or(self.short(len, what))?;
        self.rest = block;
        Ok(Behind(behind))
    }

    /// Leaves the block, which must be read to its end.
    pub(crate) fn leave(&mut self, behind: Behind<'a>, what: &'static str) -> Result<(), LabspecError> {
        self.end(what)?;
        self.rest = behind.0;
        Ok(())
    }

    /// Refuses bytes that are left.
    pub(crate) fn end(&self, what: &'static str) -> Result<(), LabspecError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(LabspecError::Left { at: self.at, what, left: size(self.rest) })
        }
    }
}

/// Refuses a number that is not the one all known files have there.
fn known(at: Bytes<u64>, what: &'static str, met: u32, all: u32, known: &'static str) -> Result<(), LabspecError> {
    if met == all {
        Ok(())
    } else {
        Err(LabspecError::Unseen { at, what, met: met.to_string(), known })
    }
}

/// A length or a count that has to be `expected`, as a part before it says.
pub(crate) fn agrees(at: Bytes<u64>, what: &'static str, says: usize, expected: usize) -> Result<(), LabspecError> {
    if says == expected {
        Ok(())
    } else {
        Err(LabspecError::Disagree { at, what, says: says as u64, expected: expected as u64 })
    }
}

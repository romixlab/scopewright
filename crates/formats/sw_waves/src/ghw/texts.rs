//! The texts of a file, which everything else names by their numbers.

use super::head::{Halt, HeadError};
use crate::bytes::{Cursor, Fault};
use crate::names::name;
use ww_si::Bytes;

/// Longest text that is read, in bytes.
const TEXT_MAX: usize = 4 << 10;
/// Most bytes of all texts.
const TEXTS_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// What a text without a name is called.
const UNNAMED: &str = "unnamed";
/// The bits of the length of a shared beginning that a byte has.
const SHARED_BITS: u32 = 5;

/// The texts, the first with the number 1.
#[derive(Debug, Clone, Default)]
pub(super) struct Texts {
    all: Vec<String>,
    held: Bytes<u64>,
    /// The bytes of the last one.
    last: Vec<u8>,
    /// How many of them the next one begins with.
    shared: usize,
}

impl Texts {
    /// Reads the next text: its own letters behind those it shares with the last one, and how many the next one shares.
    pub(super) fn read(&mut self, cursor: &mut Cursor<'_>) -> Result<(), Halt> {
        let length = cursor.rest().iter().position(|byte| is_end(*byte)).ok_or(Fault::Short)?;
        if length > TEXT_MAX - self.shared {
            return Err(Halt::Error(HeadError::TooMany("bytes of a name", TEXT_MAX as u64)));
        }
        let own = cursor.take(Bytes::new(length as u64))?;
        let shared = shared(cursor)?;
        if shared > self.shared + length {
            return Err(Fault::Damaged.into());
        }
        self.last.truncate(self.shared);
        self.last.extend_from_slice(own);
        self.shared = shared;
        // each byte is a letter
        let text = name(&self.last.iter().copied().map(char::from).collect::<String>());
        let held = self.held.get() + (text.len() + size_of::<String>()) as u64;
        if held > TEXTS_MAX.get() {
            return Err(Halt::Error(HeadError::TooMany("bytes of names", TEXTS_MAX.get())));
        }
        self.held = Bytes::new(held);
        self.all.push(text);
        Ok(())
    }

    /// Whether there is a text with the `number`; 0 stands for no text.
    pub(super) fn has(&self, number: u64) -> Option<u32> {
        let number = u32::try_from(number).ok()?;
        (number as usize <= self.all.len()).then_some(number)
    }

    /// The text with the `number`.
    pub(super) fn get(&self, number: u32) -> &str {
        let text = (number as usize).checked_sub(1).and_then(|place| self.all.get(place));
        text.filter(|text| !text.is_empty()).map_or(UNNAMED, String::as_str)
    }
}

/// Whether `byte` is no letter but ends a text.
fn is_end(byte: u8) -> bool {
    byte < 0x20 || (0x80..0xa0).contains(&byte)
}

/// How many bytes the next text shares: groups of five bits, the lowest first. Each byte but the last has its highest bit set.
fn shared(cursor: &mut Cursor<'_>) -> Result<usize, Fault> {
    let mut shared = 0_usize;
    let mut shift = 0;
    loop {
        let byte = cursor.byte()?;
        shared |= usize::from(byte & 0x1f) << shift;
        if byte & 0x80 == 0 {
            return Ok(shared);
        }
        shift += SHARED_BITS;
        if shift > 4 * SHARED_BITS {
            return Err(Fault::Damaged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Halt, HeadError, TEXT_MAX, Texts};

    #[test]
    fn a_text_begins_as_the_one_before_it() {
        let mut texts = Texts::default();
        // "std", then three letters of it and "_logic", then nothing shared and "é"
        let mut cursor = Cursor::new(b"std\x03_logic\x00\xe9\x00");
        for _ in 0..3 {
            assert!(texts.read(&mut cursor).is_ok());
        }
        assert_eq!((texts.get(1), texts.get(2), texts.get(3)), ("std", "std_logic", "é"));
        assert_eq!((texts.get(0), texts.has(3), texts.has(4)), ("unnamed", Some(3), None));
    }

    #[test]
    fn a_text_that_shares_more_than_there_is_or_is_endless_is_refused() {
        let damaged = Texts::default().read(&mut Cursor::new(b"ab\x03"));
        assert!(matches!(damaged, Err(Halt::Error(HeadError::Damaged))), "{damaged:?}");
        let long = [vec![b'a'; TEXT_MAX + 1], vec![0]].concat();
        let long = Texts::default().read(&mut Cursor::new(&long));
        assert!(matches!(long, Err(Halt::Error(HeadError::TooMany(..)))), "{long:?}");
        assert!(matches!(Texts::default().read(&mut Cursor::new(b"ab")), Err(Halt::Short)));
    }

    #[test]
    fn a_long_beginning_is_shared_in_two_bytes() {
        let mut texts = Texts::default();
        let first = [vec![b'a'; 40], vec![0x80 | 8, 1, b'b', 0]].concat();
        let mut cursor = Cursor::new(&first);
        assert!(texts.read(&mut cursor).is_ok() && texts.read(&mut cursor).is_ok());
        assert_eq!(texts.get(2), format!("{}b", "a".repeat(40)));
    }
}

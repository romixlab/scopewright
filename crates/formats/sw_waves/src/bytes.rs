//! Numbers and texts in the bytes of a file that is not made of words, for the formats FST and GHW.

use ww_si::Bytes;

/// Most bytes of a number whose length its bytes say.
const VARINT_MAX: u32 = 10;
/// The bits of such a number that a byte has.
const VARINT_BITS: u32 = 7;

/// Why something does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The bytes end before it does.
    Short,
    /// No such thing reads so.
    Damaged,
}

/// Reads bytes from their first one on.
#[derive(Debug, Clone)]
pub(crate) struct Cursor<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Cursor<'b> {
    pub(crate) fn new(bytes: &'b [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// How many bytes are read.
    pub(crate) fn at(&self) -> Bytes<u64> {
        Bytes::new(self.at as u64)
    }

    /// The bytes that are not read.
    pub(crate) fn rest(&self) -> &'b [u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    /// Whether all are read.
    pub(crate) fn is_empty(&self) -> bool {
        self.rest().is_empty()
    }

    /// The next bytes, as many as `length` says.
    pub(crate) fn take(&mut self, length: Bytes<u64>) -> Result<&'b [u8], Fault> {
        let length = usize::try_from(length.get()).ok();
        let taken = length.and_then(|length| self.rest().get(..length)).ok_or(Fault::Short)?;
        self.at += taken.len();
        Ok(taken)
    }

    /// The next bytes as an array.
    pub(crate) fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], Fault> {
        let taken = self.rest().first_chunk::<COUNT>().ok_or(Fault::Short)?;
        self.at += COUNT;
        Ok(*taken)
    }

    pub(crate) fn byte(&mut self) -> Result<u8, Fault> {
        self.array::<1>().map(|[byte]| byte)
    }

    /// A number of eight bytes, the highest first.
    pub(crate) fn long(&mut self) -> Result<u64, Fault> {
        self.array().map(u64::from_be_bytes)
    }

    /// The bytes up to the next 0, which is read too.
    pub(crate) fn until_zero(&mut self) -> Result<&'b [u8], Fault> {
        let length = self.rest().iter().position(|byte| *byte == 0).ok_or(Fault::Short)?;
        let text = self.take(Bytes::new(length as u64))?;
        self.at += 1;
        Ok(text)
    }

    /// A number in groups of seven bits, the lowest first. Each byte but the last has its highest bit set.
    pub(crate) fn varint(&mut self) -> Result<u64, Fault> {
        let mut number = 0_u64;
        for place in 0..VARINT_MAX {
            let byte = self.byte()?;
            let group = u64::from(byte & 0x7f);
            let shift = place * VARINT_BITS;
            let moved = group << shift;
            if moved >> shift != group {
                return Err(Fault::Damaged);
            }
            number |= moved;
            if byte & 0x80 == 0 {
                return Ok(number);
            }
        }
        Err(Fault::Damaged)
    }

    /// Such a number with a sign: the second highest bit of its last byte goes on in all bits above.
    pub(crate) fn signed(&mut self) -> Result<i64, Fault> {
        let mut number = 0_u64;
        for place in 0..VARINT_MAX {
            let byte = self.byte()?;
            let shift = place * VARINT_BITS;
            number |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                let above = shift + VARINT_BITS;
                if byte & 0x40 != 0 && above < u64::BITS {
                    number |= u64::MAX << above;
                }
                return Ok(number.cast_signed());
            }
        }
        Err(Fault::Damaged)
    }

    /// A [Self::varint] that counts bytes or things in memory.
    pub(crate) fn length(&mut self) -> Result<usize, Fault> {
        let length = self.varint()?;
        usize::try_from(length).ok().ok_or(Fault::Damaged)
    }
}

/// The piece of a file that is at hand, behind what was left of the one before.
#[derive(Debug, Clone, Default)]
pub(crate) struct Feed {
    bytes: Vec<u8>,
    /// How much of them is read.
    at: usize,
    /// How much of the file is before them.
    before: Bytes<u64>,
}

impl Feed {
    /// The file from the byte `at` on.
    pub(crate) fn from(at: Bytes<u64>) -> Self {
        Self { before: at, ..Self::default() }
    }

    /// Takes the next `piece` of the file.
    pub(crate) fn add(&mut self, piece: Vec<u8>) {
        self.before = self.at();
        self.bytes.drain(..self.at);
        self.at = 0;
        if self.bytes.is_empty() {
            self.bytes = piece;
        } else {
            self.bytes.extend_from_slice(&piece);
        }
    }

    /// The bytes that are not read.
    pub(crate) fn rest(&self) -> &[u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    /// Passes over the next of them, as many as `length` says, which are read.
    pub(crate) fn pass(&mut self, length: Bytes<u64>) {
        let length = usize::try_from(length.get()).unwrap_or(usize::MAX);
        self.at = self.at.saturating_add(length).min(self.bytes.len());
    }

    /// How much of the file is read.
    pub(crate) fn at(&self) -> Bytes<u64> {
        Bytes::new(self.before.get().saturating_add(self.at as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Fault, Feed};
    use ww_si::Bytes;

    #[test]
    fn numbers_of_any_length_read() {
        let of = |bytes: &[u8]| Cursor::new(bytes).varint();
        assert_eq!((of(&[0]), of(&[0x7f]), of(&[0x80, 1])), (Ok(0), Ok(127), Ok(128)));
        let most = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1];
        assert_eq!(of(&most), Ok(u64::MAX));
        assert_eq!(of(&[0x80, 0x80]), Err(Fault::Short));
        assert_eq!(of(&[0xff; 11]), Err(Fault::Damaged));
        assert_eq!(of(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 2]), Err(Fault::Damaged), "65 bits");
    }

    #[test]
    fn numbers_with_a_sign_read() {
        let of = |bytes: &[u8]| Cursor::new(bytes).signed();
        assert_eq!((of(&[0x7f]), of(&[0x40]), of(&[0x3f])), (Ok(-1), Ok(-64), Ok(63)));
        assert_eq!(of(&[0x80, 0x7f]), Ok(-128));
        let least = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x7f];
        assert_eq!(of(&least), Ok(i64::MIN));
        assert_eq!(of(&[0xff; 12]), Err(Fault::Damaged));
    }

    #[test]
    fn what_is_short_takes_nothing() {
        let mut cursor = Cursor::new(b"ab\0c");
        assert_eq!(cursor.take(Bytes::new(5)), Err(Fault::Short));
        assert_eq!((cursor.until_zero(), cursor.until_zero()), (Ok(&b"ab"[..]), Err(Fault::Short)));
        assert_eq!((cursor.at().get(), cursor.rest()), (3, &b"c"[..]));
        assert!(!cursor.is_empty());
    }

    #[test]
    fn what_is_left_of_a_piece_stands_before_the_next() {
        let mut feed = Feed::from(Bytes::new(100));
        feed.add(b"abc".to_vec());
        feed.pass(Bytes::new(2));
        feed.add(b"de".to_vec());
        assert_eq!((feed.rest(), feed.at().get()), (&b"cde"[..], 102));
        feed.pass(Bytes::new(9));
        assert_eq!((feed.rest(), feed.at().get()), (&b""[..], 105));
    }
}

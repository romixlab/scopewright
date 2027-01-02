//! What is packed in a file, unpacked up to a limit: gzip, zlib, LZ4 and FastLZ.

use crate::bytes::{Cursor, Fault};
use flate2::write::{GzDecoder, ZlibDecoder};
use std::io::{self, Write};
use ww_si::Bytes;

/// Most bytes that a byte of LZ4 stands for, and those that a short text may have beside.
const LZ4_RATIO_MAX: usize = 255;
const LZ4_MORE_MAX: usize = 64;

/// How a wave is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pack {
    Zlib,
    Lz4,
    FastLz,
}

impl Pack {
    /// The one that the byte before the waves of a block names.
    pub(super) fn of(byte: u8) -> Self {
        match byte {
            b'4' => Self::Lz4,
            b'F' => Self::FastLz,
            _ => Self::Zlib,
        }
    }

    /// The `length` bytes that `packed` stands for; `None` where it is damaged. The caller has compared the length with a
    /// limit.
    pub(super) fn unpack(self, packed: &[u8], length: usize) -> Option<Vec<u8>> {
        match self {
            Self::Zlib => zlib(packed, length),
            Self::Lz4 => lz4(packed, length),
            Self::FastLz => fastlz(packed, length),
        }
    }
}

/// Takes unpacked bytes up to a limit.
#[derive(Debug)]
struct Room {
    bytes: Vec<u8>,
    bytes_max: usize,
    is_over: bool,
}

impl Room {
    fn new(bytes_max: usize) -> Self {
        Self { bytes: Vec::new(), bytes_max, is_over: false }
    }
}

impl Write for Room {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.bytes_max - self.bytes.len() {
            self.is_over = true;
            return Err(io::Error::other("more bytes than there is room for"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Hands `packed` to `decoder` until that wants no more of it.
fn hand(mut packed: &[u8], decoder: &mut impl Write) -> io::Result<()> {
    while !packed.is_empty() {
        let taken = decoder.write(packed)?;
        if taken == 0 {
            break;
        }
        packed = packed.get(taken..).unwrap_or_default();
    }
    Ok(())
}

/// Why something does not unpack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Packed {
    /// It is damaged or cut.
    Damaged,
    /// It has more bytes than there is room for.
    TooLarge,
}

/// Unpacks gzip piece by piece.
#[derive(Debug)]
pub(super) struct Gzip(GzDecoder<Room>);

impl Gzip {
    /// Unpacks up to `bytes_max` bytes.
    pub(super) fn new(bytes_max: usize) -> Self {
        Self(GzDecoder::new(Room::new(bytes_max)))
    }

    /// Takes the next `piece`.
    pub(super) fn feed(&mut self, piece: &[u8]) -> Result<(), Packed> {
        let handed = hand(piece, &mut self.0);
        self.said(&handed)
    }

    /// What a step of the unpacking came to.
    fn said(&self, step: &io::Result<()>) -> Result<(), Packed> {
        match step {
            Ok(()) => Ok(()),
            Err(_) if self.0.get_ref().is_over => Err(Packed::TooLarge),
            Err(_) => Err(Packed::Damaged),
        }
    }

    /// All that was unpacked, whose sum is checked.
    pub(super) fn finish(mut self) -> Result<Vec<u8>, Packed> {
        // the last bytes are only written now, and there may be no room for them
        let finished = self.0.try_finish();
        self.said(&finished)?;
        self.0.finish().map(|room| room.bytes).ok().ok_or(Packed::Damaged)
    }
}

/// The `length` bytes that the zlib stream `packed` stands for.
pub(super) fn zlib(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(Room::new(length));
    hand(packed, &mut decoder).ok()?;
    let bytes = decoder.finish().ok()?.bytes;
    (bytes.len() == length).then_some(bytes)
}

/// The `length` bytes that the gzip file `packed` stands for.
pub(super) fn gzip(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut decoder = Gzip::new(length);
    decoder.feed(packed).ok()?;
    decoder.finish().ok().filter(|bytes| bytes.len() == length)
}

/// The `length` bytes that the LZ4 block `packed` stands for.
pub(super) fn lz4(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    // a length that the block cannot have is not worth the room
    if length > packed.len().saturating_mul(LZ4_RATIO_MAX).saturating_add(LZ4_MORE_MAX) {
        return None;
    }
    let mut bytes = vec![0; length];
    let taken = lz4_flex::block::decompress_into(packed, &mut bytes).ok()?;
    (taken == length).then_some(bytes)
}

/// The highest instruction of FastLZ that stands for bytes of its own, and the bits that a distance has in another.
const FASTLZ_NEAR: u8 = 0x1f;
/// The length that says that more of it follows.
const FASTLZ_LONG: usize = 7;
/// What a distance with two bytes of its own begins at, at level 2.
const FASTLZ_FAR: usize = 8191;

/// The `length` bytes that the FastLZ block `packed` stands for, of level 1 or 2.
pub(super) fn fastlz(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut cursor = Cursor::new(packed);
    let first = cursor.byte().ok()?;
    let is_second = first >> 5 == 1;
    if first >> 5 > 1 {
        return None;
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut instruction = first & FASTLZ_NEAR;
    loop {
        follow(instruction, (&mut cursor, is_second), (&mut bytes, length))?;
        if cursor.is_empty() {
            return (bytes.len() == length).then_some(bytes);
        }
        instruction = cursor.byte().ok()?;
    }
}

/// Does what an `instruction` says: writes bytes of its own, or some that are written already, once more. `None` where that
/// cannot be, or makes more bytes than `length`.
fn follow(instruction: u8, (cursor, is_second): (&mut Cursor<'_>, bool), (bytes, length): (&mut Vec<u8>, usize)) -> Option<()> {
    if instruction > FASTLZ_NEAR {
        return repeat(bytes, again(instruction, cursor, is_second).ok()?, length);
    }
    bytes.extend_from_slice(cursor.take(Bytes::new(u64::from(instruction) + 1)).ok()?);
    (bytes.len() <= length).then_some(())
}

/// Writes `run` bytes of those that stand `distance` back in `bytes` once more; `None` where there are none, or where they
/// would be more than `length` then.
fn repeat(bytes: &mut Vec<u8>, (distance, run): (usize, usize), length: usize) -> Option<()> {
    let from = bytes.len().checked_sub(distance)?;
    if run > length.checked_sub(bytes.len())? {
        return None;
    }
    // it may reach into what it writes
    for place in from..from + run {
        let byte = *bytes.get(place)?;
        bytes.push(byte);
    }
    Some(())
}

/// How far back the bytes stand that an `instruction` repeats, and how many they are.
fn again(instruction: u8, cursor: &mut Cursor<'_>, is_second: bool) -> Result<(usize, usize), Fault> {
    let run = run(usize::from(instruction >> 5), cursor, is_second)?;
    let high = instruction & FASTLZ_NEAR;
    let low = cursor.byte()?;
    let is_far = is_second && (high, low) == (FASTLZ_NEAR, u8::MAX);
    let distance = if is_far {
        usize::from(u16::from_be_bytes(cursor.array()?)) + FASTLZ_FAR
    } else {
        usize::from(u16::from_be_bytes([high, low]))
    };
    Ok((distance + 1, run + 2))
}

/// The length of a repetition that an instruction says is `said`, with what follows of it.
fn run(said: usize, cursor: &mut Cursor<'_>, is_second: bool) -> Result<usize, Fault> {
    let mut run = said;
    if said < FASTLZ_LONG {
        return Ok(run);
    }
    loop {
        let more = cursor.byte()?;
        run += usize::from(more);
        if !is_second || more != u8::MAX {
            return Ok(run);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gzip, Packed, fastlz, gzip, lz4, zlib};
    use flate2::Compression;
    use flate2::write::{GzEncoder, ZlibEncoder};
    use std::io::Write as _;

    fn zlib_of(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).expect("it has room");
        encoder.finish().expect("it has room")
    }

    fn gzip_of(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).expect("it has room");
        encoder.finish().expect("it has room")
    }

    #[test]
    fn what_was_packed_is_the_same_and_only_with_its_length() {
        let text = b"abcabcabcabcabcabc, and so on".repeat(50);
        let length = text.len();
        for (packed, unpack) in [
            (zlib_of(&text), zlib as fn(&[u8], usize) -> Option<Vec<u8>>),
            (gzip_of(&text), gzip),
            (lz4_flex::block::compress(&text), lz4),
        ] {
            assert_eq!(unpack(&packed, length).as_ref(), Some(&text));
            assert_eq!(unpack(&packed, length - 1), None);
            assert_eq!(unpack(&packed, length + 1), None);
            assert_eq!(unpack(&packed[..packed.len() / 2], length), None, "cut");
        }
    }

    #[test]
    fn gzip_without_room_for_all_is_too_large() {
        let text = vec![7; 100_000];
        let packed = gzip_of(&text);
        for room in [10, text.len() - 1] {
            let mut short = Gzip::new(room);
            assert_eq!(short.feed(&packed).and_then(|()| short.finish()), Err(Packed::TooLarge), "{room}");
        }
    }

    #[test]
    fn gzip_is_unpacked_piece_by_piece_up_to_its_room() {
        let text = vec![7; 100_000];
        let packed = gzip_of(&text);
        let mut whole = Gzip::new(text.len());
        packed.chunks(3).for_each(|piece| assert_eq!(whole.feed(piece), Ok(())));
        assert_eq!(whole.finish(), Ok(text.clone()));
        assert_eq!(Gzip::new(10).feed(b"no gzip at all"), Err(Packed::Damaged));
    }

    #[test]
    fn fastlz_repeats_what_it_wrote() {
        // "abc" of its own, then 3 + 2 bytes from 3 back
        assert_eq!(fastlz(&[2, b'a', b'b', b'c', 3 << 5, 2], 8).as_deref(), Some(&b"abcabcab"[..]));
        // level 1: 7 + 10 + 2 bytes from 1 back
        assert_eq!(fastlz(&[0, b'z', 7 << 5, 10, 0], 20), Some(vec![b'z'; 20]));
        // level 2 goes on behind a 255
        assert_eq!(fastlz(&[1 << 5, b'z', 7 << 5, 255, 1, 0], 266), Some(vec![b'z'; 266]));
    }

    #[test]
    fn damaged_fastlz_is_refused() {
        for packed in [
            &[][..],
            &[3 << 5, 0],
            &[2, b'a'],
            &[0, b'a', 1 << 5, 1],
            &[0, b'a', 1 << 5],
            &[0, b'a', 7 << 5, 255, 0],
        ] {
            assert_eq!(fastlz(packed, 4), None, "{packed:?}");
        }
    }

    #[test]
    fn a_length_that_lz4_cannot_have_makes_no_room() {
        assert_eq!(lz4(&[0x10, b'a'], usize::MAX), None);
    }
}

//! FST files, the packed waveforms that GTKWave, Verilator, Icarus and NVC write, read block by block.
//!
//! A file is blocks, each with its kind and its length: the header, how many bits each signal has, the scopes with their
//! names, and blocks of changes. A block of changes has a span of time: the values at its start, the changes of each signal
//! packed by themselves, where those stand, and a table of its times. So the signals that are not picked are never unpacked.
//!
//! [open] finds the blocks and reads the names. [Changes] then reads one block after the other, and hands the changes of all
//! its signals in the order of their times to a [Keep](crate::keep::Keep).
//!
//! The layout is the one that the author of GTKWave describes in its manual and in `fstapi`, which has the MIT licence.

mod changes;
mod file;
mod head;
mod names;
mod part;
mod places;
mod unpack;
mod waves;

pub use changes::Changes;
pub use file::{Failure, File};
pub use head::{FstError, Head, open};

use crate::bytes::Cursor;
use ww_si::Bytes;

/// The bytes before those of a block: its kind and its length, which counts itself.
const BLOCK_HEAD: Bytes<u64> = Bytes::new(9);
/// The bytes of a length.
const LENGTH: Bytes<u64> = Bytes::new(8);
/// The bytes of two numbers as long as a length.
const TWO_LENGTHS: Bytes<u64> = Bytes::new(16);
/// The length of a header, which is the same in every file.
const HEADER_LENGTH: u64 = 329;
/// What gzip begins with.
const GZIP: [u8; 2] = [0x1f, 0x8b];

/// The kinds of blocks, as the file numbers them.
mod kind {
    pub(super) const HEADER: u8 = 0;
    pub(super) const CHANGES: u8 = 1;
    pub(super) const PAUSES: u8 = 2;
    pub(super) const WIDTHS: u8 = 3;
    pub(super) const NAMES_GZIP: u8 = 4;
    pub(super) const CHANGES_ALIASED: u8 = 5;
    pub(super) const NAMES_LZ4: u8 = 6;
    pub(super) const NAMES_LZ4_TWICE: u8 = 7;
    pub(super) const CHANGES_SIGNED: u8 = 8;
    pub(super) const PACKED: u8 = 254;
    pub(super) const SKIPPED: u8 = 255;
}

/// Whether a file of `size` bytes that begins with `head` is an FST file: its first block is a header, or all of it packed.
pub(crate) fn is_known(head: &[u8], size: u64) -> bool {
    let mut cursor = Cursor::new(head);
    let (Ok(first), Ok(length)) = (cursor.byte(), cursor.long()) else {
        return false;
    };
    let is_gzip = || cursor.rest().get(LENGTH.get() as usize..).is_some_and(|packed| packed.starts_with(&GZIP));
    match first {
        kind::HEADER => length == HEADER_LENGTH,
        kind::PACKED => length < size && is_gzip(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_known;

    #[test]
    fn a_file_is_known_by_its_first_block() {
        let header = [0, 0, 0, 0, 0, 0, 0, 1, 0x49, 0, 0];
        assert!(is_known(&header, 400));
        let packed = [&[254, 0, 0, 0, 0, 0, 0, 0, 90][..], &[0; 8], &[0x1f, 0x8b, 8]].concat();
        assert!(is_known(&packed, 91) && !is_known(&packed, 90));
        for other in [&b"$date"[..], b"", &[0; 20], &header[..8], &packed[..17]] {
            assert!(!is_known(other, 400), "{other:?}");
        }
    }
}

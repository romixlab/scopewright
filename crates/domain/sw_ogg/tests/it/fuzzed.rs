//! What must hold for any bytes, shared by the fuzz target `ogg` and the tests.

use std::io::Cursor;
use sw_ogg::OggFile;

/// `data` with the right checksum on every page: a change inside a page then reaches the decoders.
pub fn repaired(data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    let mut at = 0;
    while let Some(len) = data.get(at..).and_then(page_len) {
        if let Some(page) = data.get_mut(at..at + len) {
            put_checksum(page);
        }
        at += len;
    }
    data
}

/// The length of the whole page `bytes` begin with.
fn page_len(bytes: &[u8]) -> Option<usize> {
    let count = usize::from(*bytes.get(26)?);
    let laces = bytes.get(27..27 + count)?;
    let len = 27 + count + laces.iter().map(|lace| usize::from(*lace)).sum::<usize>();
    (bytes.starts_with(b"OggS") && len <= bytes.len()).then_some(len)
}

/// Writes the checksum of `page` into it, computed bit by bit.
fn put_checksum(page: &mut [u8]) {
    if let Some(field) = page.get_mut(22..26) {
        field.fill(0);
    }
    let crc = page.iter().fold(0u32, |crc, byte| {
        (0..8).fold(
            crc ^ (u32::from(*byte) << 24),
            |crc, _| {
                if crc >> 31 == 1 { (crc << 1) ^ 0x04c1_1db7 } else { crc << 1 }
            },
        )
    });
    if let Some(field) = page.get_mut(22..26) {
        field.copy_from_slice(&crc.to_le_bytes());
    }
}

/// Reads `data` as it is and with its checksums repaired: the samples of each channel of the second, none for a file that is
/// refused.
///
/// # Panics
///
/// A block goes back, holds no whole samples or holds no numbers.
pub fn check(data: &[u8]) -> Option<u64> {
    read(data);
    read(&repaired(data))
}

/// Reads `data` to its end: its samples.
fn read(data: &[u8]) -> Option<u64> {
    let mut file = OggFile::open(Cursor::new(data)).ok()?;
    let channels = usize::from(file.head().channels.get());
    let mut block = Vec::new();
    let mut end = 0;
    while let Some(first) = file.next_block(&mut block).expect("memory reads") {
        assert!(first.get() >= end, "a block goes back");
        assert!(!block.is_empty(), "a block without samples");
        assert_eq!(block.len() % channels, 0, "part of a sample");
        assert!(block.iter().all(|value| value.is_finite()), "a sample that is no number");
        end = first.get() + (block.len() / channels) as u64;
    }
    Some(end)
}

//! Files whose bytes arrive in pieces give the same as those that are here whole.

use crate::fuzzed::repaired;
use exact_units::Bytes;
use std::io::{Cursor, Read, Seek};
use sw_ogg::{Damage, Head, OggError, OggFile, Opening};
use sw_sound_testkit::asking::{Asking, BLOCK_LEN, Giver};
use sw_sound_testkit::ogg;

/// What a file gave.
#[derive(Debug, PartialEq)]
struct Given {
    head: Head,
    /// Each block: its first sample, its values as bits, and the damage known then.
    blocks: Vec<(u64, Vec<u32>, Damage)>,
    /// The damage known at the end.
    damage: Damage,
}

/// The bytes `error` wants.
fn wanted(error: &OggError) -> Option<(Bytes<u64>, Bytes<u32>)> {
    match error {
        OggError::Wanted { at, len } => Some((*at, *len)),
        _ => None,
    }
}

/// Reads the blocks of `file` to its end, served by `giver`.
fn rest<R: Read + Seek>(file: &mut OggFile<R>, giver: &Giver) -> Given {
    let (mut blocks, mut block) = (Vec::new(), Vec::new());
    while let Some(first) = giver.serve(wanted, || file.next_block(&mut block)).expect("memory reads") {
        blocks.push((first.get(), block.iter().map(|value| value.to_bits()).collect(), file.damage()));
    }
    Given { head: file.head().clone(), blocks, damage: file.damage() }
}

/// Reads `source` twice, served by `giver`: what it gave, or why it is refused.
fn read<R: Read + Seek>(source: R, giver: &Giver) -> Result<Given, String> {
    let mut opening = Opening::new(source);
    let mut file = giver.serve(wanted, || opening.step()).map_err(|e| e.to_string())?;
    let once = rest(&mut file, giver);
    file.rewind().expect("memory seeks");
    assert!(once == rest(&mut file, giver), "other sound the second time");
    Ok(once)
}

/// Asserts that `bytes` give the same however they arrive.
fn assert_same(bytes: &[u8], name: &str) {
    let (_, nobody) = Asking::twice(&[]);
    let whole = read(Cursor::new(bytes), &nobody);
    let (source, giver) = Asking::twice(bytes);
    assert!(read(source, &giver) == whole, "{name}, asked twice");
    for block in [Bytes::new(1000), BLOCK_LEN] {
        let (source, giver) = Asking::in_blocks(bytes, block);
        assert!(read(source, &giver) == whole, "{name}, in blocks of {}", block.get());
    }
}

/// `file` with the byte at `at` changed.
fn hurt(file: &[u8], at: usize) -> Vec<u8> {
    let mut file = file.to_vec();
    file[at] ^= 0x10;
    file
}

#[test]
fn a_file_that_arrives_in_pieces_is_the_same_sound() {
    for (name, bytes) in [
        ("mono.opus", ogg::MONO_OPUS),
        ("stereo.opus", ogg::STEREO_OPUS),
        ("long.opus", ogg::LONG_OPUS),
        ("mono.ogg", ogg::MONO_VORBIS),
        ("long.ogg", ogg::LONG_VORBIS),
        ("six.ogg", ogg::SIX_VORBIS),
        ("flac.oga", ogg::FLAC),
        ("nothing", b"".as_slice()),
    ] {
        assert_same(bytes, name);
    }
}

#[test]
fn a_damaged_file_that_arrives_in_pieces_has_the_same_damage() {
    let long = ogg::LONG_OPUS;
    let pages = ogg::pages(long);
    assert_same(&hurt(long, pages[6] + 100), "a damaged page");
    assert_same(&hurt(long, pages[1] + 30), "damaged tags");
    assert_same(&[&long[..pages[2]], b"no page", &long[pages[2]..]].concat(), "junk before the sound");
    assert_same(&[&long[..pages[1]], &long[pages[2]..]].concat(), "no tags");
    assert_same(&long[..pages[8] + 40], "cut");
    assert_same(&long[..pages[2]], "no sound");
    assert_same(&[ogg::MONO_OPUS, ogg::MONO_VORBIS].concat(), "two sounds in a row");
}

// the tags are longer than what is kept of the file
#[test]
fn a_file_with_long_tags_opens_from_four_blocks() {
    let bytes = with_long_tags(ogg::LONG_OPUS);
    assert!(bytes.len() as u64 > 5 * BLOCK_LEN.get(), "{} bytes", bytes.len());
    let mut file = OggFile::open(Cursor::new(&bytes)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(file.head().samples.map(|n| n.get()), Some(u64::from(ogg::LONG_OPUS_SAMPLES.get())));
    assert!(file.next_block(&mut Vec::new()).expect("memory reads").is_some());
    assert_same(&bytes, "long tags");
}

/// `file`, an Opus file, with 2 MB of other text in its tags.
fn with_long_tags(file: &[u8]) -> Vec<u8> {
    let pages = ogg::pages(file);
    let mut out = file[..pages[1]].to_vec();
    let serial = &file[pages[1] + 14..pages[1] + 18];
    let body = [b"OpusTags\x01\0\0\0v\x01\0\0\0\xff\xff\xff\x00".as_slice(), &vec![b'x'; 2_000_000]].concat();
    let count = body.len() / (255 * 255) + 1;
    for n in 0..count {
        let from = n * 255 * 255;
        let part = &body[from..body.len().min(from + 255 * 255)];
        let mut laces = vec![255u8; part.len() / 255];
        if n + 1 == count {
            laces.push((part.len() % 255) as u8);
        }
        let flags = u8::from(n > 0);
        let granule = if n + 1 == count { 0i64 } else { -1 };
        out.extend_from_slice(b"OggS\0");
        out.push(flags);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(serial);
        out.extend_from_slice(&(n as u32 + 1).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(laces.len() as u8);
        out.extend_from_slice(&laces);
        out.extend_from_slice(part);
    }
    for (n, at) in pages[2..].iter().enumerate() {
        let end = pages.get(n + 3).copied().unwrap_or(file.len());
        let mut page = file[*at..end].to_vec();
        page[18..22].copy_from_slice(&((count + 1 + n) as u32).to_le_bytes());
        out.extend_from_slice(&page);
    }
    repaired(&out)
}

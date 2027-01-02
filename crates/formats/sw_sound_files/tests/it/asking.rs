//! Files whose bytes arrive in pieces give the same as those that are here whole, block for block.

use crate::every;
use crate::made::aac_caf;
use exact_units::Bytes;
use std::io::Cursor;
use sw_sound_files::{Damage, Head, Opening, SoundFile, SoundFileError};
use sw_sound_testkit::asking::{Asking, BLOCK_LEN, Giver};
use sw_sound_testkit::{files, ogg};
use symphonia_core::io::MediaSource;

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
fn wanted(error: &SoundFileError) -> Option<(Bytes<u64>, Bytes<u32>)> {
    match error {
        SoundFileError::Wanted { at, len } => Some((*at, *len)),
        _ => None,
    }
}

/// Reads the blocks of `file` to its end, served by `giver`.
fn rest(file: &mut SoundFile, giver: &Giver) -> Given {
    let (mut blocks, mut block) = (Vec::new(), Vec::<f32>::new());
    while let Some(first) = giver.serve(wanted, || file.next_block(&mut block)).expect("memory reads") {
        blocks.push((first.get(), block.iter().map(|value| value.to_bits()).collect(), file.damage()));
    }
    Given { head: file.head().clone(), blocks, damage: file.damage() }
}

/// Reads `source`, served by `giver`, to its end, again from its start and from its middle: what it gave, or why it is
/// refused.
fn read(source: Box<dyn MediaSource>, giver: &Giver) -> Result<(Given, Option<Given>), String> {
    let mut opening = Opening::new(source, None).expect("memory seeks");
    let mut file = giver.serve(wanted, || opening.step()).map_err(|e| e.to_string())?;
    let once = rest(&mut file, giver);
    file.rewind().expect("memory seeks");
    assert!(once == rest(&mut file, giver), "other sound the second time");
    let middle = file.head().samples.map_or(0, |samples| samples.get() / 2);
    let half = file.seek(exact_units::Index::new(middle)).then(|| rest(&mut file, giver));
    Ok((once, half))
}

/// Asserts that `bytes` give the same however they arrive: refused once each, and in `blocks` of which four are kept.
fn assert_same(bytes: &[u8], name: &str, blocks: &[Bytes<u64>]) {
    let (_, nobody) = Asking::twice(&[]);
    let whole = read(Box::new(Cursor::new(bytes.to_vec())), &nobody);
    let (source, giver) = Asking::twice(bytes);
    assert!(read(Box::new(source), &giver) == whole, "{name}, asked twice");
    for block in blocks {
        let (source, giver) = Asking::in_blocks(bytes, *block);
        assert!(read(Box::new(source), &giver) == whole, "{name}, in blocks of {}", block.get());
    }
}

/// Blocks so short that four of them hold less than most clips, and those of a browser.
const BLOCKS: [Bytes<u64>; 2] = [Bytes::new(1000), BLOCK_LEN];

#[test]
fn a_file_that_arrives_in_pieces_is_the_same_sound() {
    for file in every().chain([files::PLAIN_MP3]) {
        assert_same(file.bytes, file.name, &BLOCKS);
    }
    for (name, bytes) in [
        ("long.opus", ogg::LONG_OPUS),
        ("long.ogg", ogg::LONG_VORBIS),
        ("ac3.mp4", files::AC3_MP4),
        ("frag.mp4", files::FRAGMENTS_MP4),
        ("aac.caf", aac_caf(11_025, 1024).as_slice()),
        ("nothing", b"".as_slice()),
        ("no sound", [7; 5000].as_slice()),
    ] {
        assert_same(bytes, name, &BLOCKS);
    }
}

#[test]
fn a_damaged_file_that_arrives_in_pieces_has_the_same_damage() {
    for file in every() {
        assert_same(&file.bytes[..file.bytes.len() * 7 / 10], &format!("{} cut", file.name), &BLOCKS);
        let mut hurt = file.bytes.to_vec();
        let middle = hurt.len() / 2;
        hurt[middle..middle + 300].fill(0x55);
        assert_same(&hurt, &format!("{} hurt", file.name), &BLOCKS);
    }
}

/// `count` pieces that `piece` makes, one after the other.
fn repeated(count: usize, piece: impl Fn() -> Vec<u8>) -> Vec<u8> {
    (0..count).flat_map(|_| piece()).collect()
}

/// `file`, a FLAC file, with 2 MB of a tag and 3 MB of a picture after its first block.
fn long_flac(file: &[u8]) -> Vec<u8> {
    const FIRST_END: usize = 4 + 4 + 34;
    let block = |kind: u8, body: &[u8]| {
        let [_, len @ ..] = (body.len() as u32).to_be_bytes();
        [&[kind][..], &len, body].concat()
    };
    let tag = [b"NOTE=".as_slice(), &vec![b'x'; 2_000_000]].concat();
    let tags = [&[0, 0, 0, 0, 1, 0, 0, 0][..], &(tag.len() as u32).to_le_bytes(), &tag].concat();
    let picture = block(6, &vec![0xff; 3_000_000]);
    [&file[..FIRST_END], &block(4, &tags), &picture, &file[FIRST_END..]].concat()
}

/// `file`, an MP3 file, behind a tag of 4 MB, a frame every 20 kB.
fn long_mp3(file: &[u8]) -> Vec<u8> {
    const FRAME_LEN: u32 = 20_000;
    let frames = repeated(200, || {
        let body = [b"\0".as_slice(), &vec![b'x'; FRAME_LEN as usize - 1]].concat();
        [b"TIT2".as_slice(), &FRAME_LEN.to_be_bytes(), &[0, 0], &body].concat()
    });
    let len = [21, 14, 7, 0].map(|shift| (frames.len() >> shift) as u8 & 0x7f);
    [b"ID3\x03\0\0".as_slice(), &len, &frames, file].concat()
}

/// `file`, a WAV file whose sound begins after 12 bytes and chunks, behind 3 MB of tags and with its sound 100 times.
fn long_wav(file: &[u8]) -> Vec<u8> {
    let data = file.windows(4).position(|id| id == b"data").expect("sound");
    let sound = file[data + 8..].repeat(100);
    let tags = repeated(50, || {
        let text = vec![b'x'; 60_000];
        let list = [b"INFOICMT".as_slice(), &(text.len() as u32).to_le_bytes(), &text].concat();
        [b"LIST".as_slice(), &(list.len() as u32).to_le_bytes(), &list].concat()
    });
    [
        &file[..12],
        &tags,
        &file[12..data],
        b"data",
        &(sound.len() as u32).to_le_bytes(),
        &sound,
    ]
    .concat()
}

/// A Core Audio file whose table of packets is followed by 3 MB of nothing in its chunk.
fn long_caf() -> Vec<u8> {
    const MORE: usize = 3_000_000;
    let file = aac_caf(11_025, 1024);
    let table = file.windows(4).position(|id| id == b"pakt").expect("a table") + 4;
    let len = u64::from_be_bytes(file[table..table + 8].try_into().expect("8 bytes"));
    let end = table + 8 + len as usize;
    [
        &file[..table],
        &(len + MORE as u64).to_be_bytes(),
        &file[table + 8..end],
        &vec![0; MORE],
        &file[end..],
    ]
    .concat()
}

// each has more before its sound than the source keeps
#[test]
fn a_file_with_a_long_head_opens_from_four_blocks() {
    for (name, long, short) in [
        ("flac", long_flac(files::TONE_FLAC.bytes), files::TONE_FLAC.bytes.to_vec()),
        ("mp3", long_mp3(files::PLAIN_MP3.bytes), files::PLAIN_MP3.bytes.to_vec()),
        ("wav", long_wav(files::TONE_WAV.bytes), files::TONE_WAV.bytes.to_vec()),
        ("caf", long_caf(), aac_caf(11_025, 1024)),
    ] {
        assert!(long.len() as u64 > 8 * BLOCK_LEN.get(), "{name}: {} bytes", long.len());
        let (long_sound, short_sound) = (crate::read(&long), crate::read(&short));
        assert!(long_sound.values.starts_with(&short_sound.values), "{name}: other samples");
        assert_same(&long, name, &[BLOCK_LEN]);
    }
}

// a source that lacks bytes is no source that ends, and its error is no other one
#[test]
fn what_is_lacking_is_named() {
    let (source, _giver) = Asking::twice(files::TONE_WAV.bytes);
    let mut opening = Opening::new(Box::new(source), None).expect("memory seeks");
    let error = opening.step().expect_err("nothing is here");
    assert_eq!(error.to_string(), "16 bytes of the file from byte 0 on are not here yet");
    assert_eq!(wanted(&error), Some((Bytes::new(0), Bytes::new(16))));
    let (source, _giver) = Asking::twice(files::TONE_WAV.bytes);
    let error = SoundFile::open(Box::new(source), None).expect_err("nothing is here");
    assert!(matches!(error, SoundFileError::Wanted { .. }), "{error}");
}

#[test]
fn a_file_is_given_once() {
    for bytes in [files::TONE_WAV.bytes, ogg::MONO_OPUS] {
        let mut opening = Opening::new(Box::new(Cursor::new(bytes)), None).expect("memory seeks");
        assert!(opening.step().is_ok(), "it opens");
        assert!(matches!(opening.step(), Err(SoundFileError::Read(_))), "it is gone");
    }
}

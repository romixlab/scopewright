//! WAV and FLAC files give what `eventfull_symphonia`, another reader of them, gives.

use crate::damaged::written;
use crate::{COMMON, open, rest};
use std::io::{Cursor, ErrorKind};
use sw_sound_files::SampleValue;
use sw_sound_testkit::files::File;
use sw_sound_testkit::{Clip, saw};
use symphonia_core::errors::Error;

/// Most blocks in a row that do not decode before a file is over.
const LOSSES_MAX: usize = 64;

/// What the other reader says of a file.
#[derive(Debug, PartialEq)]
struct Said {
    names: (&'static str, &'static str),
    bits: Option<u32>,
    encoding: String,
    shape: (u32, u16),
    samples: Option<u64>,
    tags: Vec<(String, String)>,
}

/// What the other reader makes of `bytes`: what it says and every value, silence in the holes. None where it refuses them.
fn other<T: eventfull_symphonia::FileSample>(bytes: &[u8]) -> Option<(Said, Vec<T>)> {
    let mut file = eventfull_symphonia::SoundFile::open(Box::new(Cursor::new(bytes.to_vec())), None).ok()?;
    let shape = file.info().shape();
    let (details, rate) = (file.details(), i128::from(shape.rate.get()));
    // a length in ns of so many samples, rounded either way
    let samples = file
        .info()
        .length
        .map(|length| ((i128::from(length.0) * rate + 500_000_000) / 1_000_000_000) as u64);
    let said = Said {
        names: (details.container, details.codec),
        bits: details.bits,
        encoding: format!("{:?}", file.encoding()),
        shape: (shape.rate.get(), shape.channels.get()),
        samples,
        tags: details.tags.clone(),
    };
    let channels = usize::from(shape.channels.get());
    let (mut values, mut block, mut losses) = (Vec::<T>::new(), Vec::new(), 0);
    while losses < LOSSES_MAX {
        match file.next_block(&mut block) {
            Ok(Some(first)) => {
                values.resize(usize::try_from(first).expect("small") * channels, T::default());
                values.extend_from_slice(&block);
                losses = 0;
            }
            Ok(None) => break,
            Err(eventfull_symphonia::SymphoniaError::Decode(Error::DecodeError(_))) => losses += 1,
            Err(eventfull_symphonia::SymphoniaError::Decode(Error::IoError(e))) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => panic!("{e}"),
        }
    }
    Some((said, values))
}

/// Asserts that `bytes` give the same values here and there.
fn assert_same_values<T>(bytes: &[u8], name: &str)
where
    T: SampleValue + eventfull_symphonia::FileSample + PartialEq,
{
    let Some((_, theirs)) = other::<T>(bytes) else { return };
    let ours = rest::<T>(&mut open(bytes, None));
    assert_eq!(ours.values.len(), theirs.len(), "{name}: as many values");
    assert!(ours.values == theirs, "{name}: other values");
}

/// Asserts that `bytes` say and give the same here and there.
fn assert_same(bytes: &[u8], name: &str) {
    let (theirs, _) = other::<f32>(bytes).unwrap_or_else(|| panic!("{name}: refused there"));
    let file = open(bytes, None);
    let head = file.head();
    let ours = Said {
        names: (head.container, head.codec),
        bits: head.bits.map(|bits| bits.get()),
        encoding: format!("{:?}", head.encoding),
        shape: (head.shape.rate.get(), head.shape.channels.get()),
        samples: head.samples.map(|samples| samples.get()),
        tags: head.tags.clone(),
    };
    assert_eq!(ours, theirs, "{name}");
    assert_same_values::<f32>(bytes, name);
    if !ours.encoding.starts_with("Float") {
        // floats are rounded here and cut there
        assert_same_values::<i16>(bytes, name);
        assert_same_values::<i32>(bytes, name);
    }
}

/// Files the testkit writes, by name.
fn clips() -> Vec<(String, Vec<u8>)> {
    let mut clips = Vec::new();
    for bytes in [1, 2, 3, 4] {
        let clip = Clip { rate: 8000, bytes };
        let values: Vec<i64> = saw(u32::from(bytes) * 8).step_by(7).take(20_000).collect();
        let name = format!("saw{bytes}.wav");
        clips.push((name.clone(), written(&name, |path| clip.wav_channels(path, 2, &values))));
        if bytes < 4 {
            let name = format!("saw{bytes}.flac");
            clips.push((name.clone(), written(&name, |path| clip.flac(path, &values))));
        }
    }
    let clip = Clip { rate: 8000, bytes: 2 };
    let values: Vec<i64> = saw(16).take(9000).collect();
    let made = "2026-12-28";
    clips.push(("bext.wav".to_owned(), written("bext.wav", |path| clip.bwf(path, &values, (made, "10:11:12")))));
    clips.push(("made.wav".to_owned(), written("made.wav", |path| clip.wav_created(path, &values, made))));
    clips.push(("made.flac".to_owned(), written("made.flac", |path| clip.flac_dated(path, &values, made))));
    clips
}

/// Every WAV and FLAC file, by name.
fn all() -> Vec<(String, Vec<u8>)> {
    let clip = |file: File| (file.name.to_owned(), file.bytes.to_vec());
    COMMON.into_iter().map(clip).chain(clips()).collect()
}

/// Where the sound of `bytes` begins, a WAV or FLAC file.
fn sound_of(bytes: &[u8]) -> usize {
    if bytes.starts_with(b"RIFF") {
        return bytes.windows(4).position(|id| id == b"data").expect("sound") + 8;
    }
    let mut at = 4;
    loop {
        let [kind, a, b, c] = bytes[at..at + 4].try_into().expect("4 bytes");
        at += 4 + u32::from_be_bytes([0, a, b, c]) as usize;
        if kind & 0x80 != 0 {
            return at;
        }
    }
}

#[test]
fn a_file_says_and_gives_the_same_as_there() {
    for (name, bytes) in all() {
        assert_same(&bytes, &name);
    }
}

#[test]
fn a_damaged_file_gives_the_same_as_there() {
    for (name, bytes) in all() {
        let from = sound_of(&bytes);
        for n in 0..40 {
            let mut hurt = bytes.clone();
            let at = from + (bytes.len() - from) * n / 40;
            hurt[at] ^= 0x10;
            assert_same_values::<f32>(&hurt, &format!("{name}, byte {at} changed"));
            let end = hurt.len().min(at + 1500);
            hurt[at..end].fill(0x55);
            assert_same_values::<f32>(&hurt, &format!("{name}, 1500 bytes from {at} on overwritten"));
        }
    }
}

#[test]
fn a_cut_file_gives_the_same_as_there() {
    for (name, bytes) in all() {
        let from = sound_of(&bytes);
        for n in 1..20 {
            let end = from + (bytes.len() - from) * n / 20;
            let cut = &bytes[..end];
            if name.ends_with(".flac") {
                assert_same_values::<f32>(cut, &format!("{name}, cut at {end}"));
                continue;
            }
            // the other reader may leave out the last block of a WAV file when it is not whole
            let (_, theirs) = other::<f32>(cut).unwrap_or_else(|| panic!("{name}, cut at {end}, is refused there"));
            assert!(rest::<f32>(&mut open(cut, None)).values.starts_with(&theirs), "{name}, cut at {end}");
        }
    }
}

#[test]
fn a_file_behind_something_else_gives_the_same_as_there() {
    let tag = b"ID3\x04\0\0\0\0\0\x0cTIT2\0\0\0\x02\0\0\x03x".as_slice();
    for (name, bytes) in all() {
        for (before, what) in [
            (tag, "a tag"),
            ([0; 100].as_slice(), "zeros"),
            ([b'x'; 70_000].as_slice(), "other bytes"),
        ] {
            let bytes = [before, &bytes].concat();
            assert!(other::<f32>(&bytes).is_some(), "{name} behind {what} opens there");
            assert_same_values::<f32>(&bytes, &format!("{name} behind {what}"));
        }
    }
}

// as a program writes into a pipe: it cannot go back and fill in the lengths
#[test]
fn a_wav_file_of_unknown_length_is_read_to_its_end() {
    let mut bytes = written("pipe.wav", |path| Clip { rate: 8000, bytes: 2 }.wav(path, &[1, 2, 3, 4]));
    let sound = sound_of(&bytes);
    bytes[4..8].fill(0xff);
    bytes[sound - 4..sound].fill(0xff);
    let read = rest::<i16>(&mut open(&bytes, None));
    assert_eq!((read.head.samples, read.damage.is_cut), (None, false));
    assert_eq!(read.values, [1, 2, 3, 4]);
    assert_same_values::<i16>(&bytes, "pipe.wav");
}

#[test]
fn the_laws_are_read_in_a_wav_file() {
    let format = |tag: u8| {
        [
            &[18, 0, 0, 0, tag, 0, 1, 0][..],
            &8000u32.to_le_bytes(),
            &8000u32.to_le_bytes(),
            &[1, 0, 8, 0, 0, 0],
        ]
        .concat()
    };
    for (tag, codec, values) in [(6, "pcm_alaw", [-5504, 5504, -8, 8]), (7, "pcm_mulaw", [-32_124, 32_124, 0, 0])] {
        let sound = if tag == 6 {
            [0x00, 0x80, 0x55, 0xd5]
        } else {
            [0x00, 0x80, 0x7f, 0xff]
        };
        let bytes = [b"RIFF\x2a\0\0\0WAVEfmt ".as_slice(), &format(tag), b"data\x04\0\0\0", &sound].concat();
        let read = rest::<i16>(&mut open(&bytes, None));
        assert_eq!((read.head.codec, read.head.samples.map(|n| n.get()), read.head.bits), (codec, Some(4), None));
        assert_eq!(read.values, values, "{codec}");
    }
}

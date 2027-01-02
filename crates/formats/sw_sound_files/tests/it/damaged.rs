//! Files cut short and files with a damaged part: what is left keeps its place.

use crate::made::aac_caf;
use crate::{Read, every, open, read, refused, rest};
use exact_units::Index;
use std::path::Path;
use sw_sound_files::{Damage, SoundFileError};
use sw_sound_testkit::files;
use sw_sound_testkit::{Clip, saw};

#[test]
fn a_file_cut_short_gives_its_good_part() {
    for file in every() {
        let whole = read(file.bytes);
        let cut = &file.bytes[..file.bytes.len() * 7 / 10];
        if file.container == "mp4" || file.name == "alac.caf" {
            // the list of its packets stood at the end
            assert!(matches!(refused(cut), SoundFileError::Header { .. }), "{}", file.name);
            continue;
        }
        let part = read(cut);
        assert!(part.damage.is_cut, "{}", file.name);
        assert!(!part.damage.has_holes(), "{}: {:?}", file.name, part.damage);
        assert!(part.samples() * 2 > whole.samples(), "{}: {} samples", file.name, part.samples());
        assert!(part.values[..] == whole.values[..part.values.len()], "{}: other samples", file.name);
    }
}

#[test]
fn an_mp4_file_whose_sound_is_cut_gives_its_good_part() {
    // its list of packets now stands before the sound, which moves by as much
    let bytes = files::AAC_M4A.bytes;
    let (sound, list) = (36, bytes.windows(4).position(|name| name == b"moov").expect("a list") - 4);
    let mut moved = [&bytes[..sound], &bytes[list..], &bytes[sound..list]].concat();
    let places = moved.windows(4).position(|name| name == b"stco").expect("places") + 12;
    let place = u32::from_be_bytes(moved[places..places + 4].try_into().expect("4 bytes")) + (bytes.len() - list) as u32;
    moved[places..places + 4].copy_from_slice(&place.to_be_bytes());
    let whole = read(&moved);
    assert_eq!((whole.samples(), whole.damage), (11_025, Damage::default()));
    let part = read(&moved[..moved.len() - 1500]);
    assert!(part.damage.is_cut);
    assert!((2000..11_025).contains(&part.samples()), "{} samples", part.samples());
    assert!(part.values[..] == whole.values[..part.values.len()], "other samples");
}

#[test]
fn a_core_audio_file_whose_sound_is_cut_gives_its_good_part() {
    let bytes = aac_caf(11_025, 1024);
    let (whole, part) = (read(&bytes), read(&bytes[..bytes.len() - 1500]));
    assert!(part.damage.is_cut && !part.damage.has_holes(), "{:?}", part.damage);
    assert!((2000..11_025).contains(&part.samples()), "{} samples", part.samples());
    assert!(part.values[..] == whole.values[..part.values.len()], "other samples");
}

#[test]
fn a_damaged_mp3_file_keeps_its_time() {
    let whole = read(files::LAME_MP3.bytes);
    let mut bytes = files::LAME_MP3.bytes.to_vec();
    let from = bytes.len() / 3;
    bytes[from..from + 900].fill(0x55);
    let damaged = read(&bytes);
    assert_eq!(damaged.samples(), whole.samples());
    assert!(damaged.damage.has_holes() && !damaged.damage.is_cut, "{:?}", damaged.damage);
    // the last frames take nothing from the damaged ones
    for n in whole.values.len() - 2000..whole.values.len() {
        assert!((whole.values[n] - damaged.values[n]).abs() < 1e-3, "at {n}");
    }
}

#[test]
fn a_damaged_packet_of_an_mp4_file_is_a_hole() {
    let whole = read(files::ALAC_M4A.bytes);
    let mut bytes = files::ALAC_M4A.bytes.to_vec();
    // the first packet, which begins after the head of the box of sound
    bytes[44..300].fill(0xff);
    let mut file = open(&bytes, None);
    let damaged: Read<f32> = rest(&mut file);
    assert_eq!((damaged.samples(), damaged.damage.losses.get()), (whole.samples(), 1));
    assert!(damaged.values[8192..] == whole.values[8192..], "the second packet");
    assert_eq!(file.missing().as_deref(), Some("damaged parts are left out"));
}

#[test]
fn junk_around_the_frames_of_an_mp3_file_is_passed() {
    let bytes = files::PLAIN_MP3.bytes;
    let whole = read(bytes);
    let tagged = [&b"ID3\x04\0\0\0\0\0\x03xyz"[..], &[0; 700], bytes, b"TAG", &[b'x'; 125]].concat();
    let read = read(&tagged);
    assert_eq!(read.damage, Damage::default(), "zeros and tags are no damage");
    assert!(read.values == whole.values, "other samples");
}

/// The bytes of the file `name` that `write` writes.
pub(crate) fn written(name: &str, write: impl FnOnce(&Path) -> std::io::Result<()>) -> Vec<u8> {
    let folder = std::env::temp_dir().join(format!("sw_sound_files-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(name);
    write(&path).expect("written");
    let bytes = std::fs::read(&path).expect("read");
    std::fs::remove_dir_all(&folder).expect("removed");
    bytes
}

#[test]
fn a_wav_file_cut_short_says_so() {
    let bytes = written("tone.wav", |path| Clip { rate: 8000, bytes: 2 }.wav(path, &vec![1000; 4000]));
    assert_eq!((read(&bytes).samples(), read(&bytes).damage), (4000, Damage::default()));
    let cut = read(&bytes[..bytes.len() - 5000]);
    assert!(cut.damage.is_cut);
    assert!((1000..=1500).contains(&cut.samples()), "{} samples", cut.samples());
    // the head says what the file promised, and a place past what is there is not reached
    let mut file = open(&bytes[..bytes.len() - 5000], None);
    assert_eq!((file.head().samples.map(|n| n.get()), file.damage().is_cut), (Some(4000), false));
    assert!(file.seek(Index::new(1400)) && !file.seek(Index::new(1501)));
}

#[test]
fn a_damaged_flac_file_keeps_its_time_and_says_so() {
    let values: Vec<i64> = saw(16).step_by(7).take(60_000).collect();
    let bytes = written("saw.flac", |path| Clip { rate: 8000, bytes: 2 }.flac(path, &values));
    let whole = read(&bytes);
    assert_eq!(whole.damage, Damage::default());
    let mut hurt = bytes.clone();
    let middle = hurt.len() / 2;
    hurt[middle..middle + 50].fill(0x55);
    let hurt = read(&hurt);
    assert_eq!((hurt.samples(), hurt.damage.is_cut), (whole.samples(), false));
    assert!(hurt.damage.has_holes(), "{:?}", hurt.damage);
    let last = whole.values.len() - 100;
    assert!(hurt.values[last..] == whole.values[last..], "other samples after the hole");
    let cut = read(&bytes[..middle]);
    assert!(cut.damage.is_cut && cut.samples() < whole.samples(), "{} samples", cut.samples());
}

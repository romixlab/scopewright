//! Files cut short and damaged: what is left keeps its place, and the person is told what is not there.

use eventfull_reader_module::api::Short;
use sw_sound_reader::SOUND;
use sw_sound_testkit::files::{AC3_MP4, ALAC_M4A, FILM_MP4, FRAGMENTS_MP4, LAME_MP3};
use sw_sound_testkit::{Clip, saw};

use crate::direct::{open, read, written};
use crate::host::{Got, Job};

/// Checks that `got` has the samples and gaps the file `bytes` gives by itself.
fn assert_as_there(name: &str, bytes: &[u8], got: &Got) {
    let direct = read(&mut open(name, bytes));
    assert_eq!(got.gaps, direct.gaps, "{name}");
    assert!(got.values == direct.values, "{name}: other samples");
}

#[test]
fn a_file_cut_short_gives_its_good_part_and_says_so() {
    let bytes = written("tone.wav", |path| Clip { rate: 8000, bytes: 2 }.wav(path, &vec![1000; 4000]));
    let cut = &bytes[..bytes.len() - 5000];
    let got = Job::new("tone.wav", cut).got();
    assert_as_there("tone.wav", cut, &got);
    let there = got.values.len();
    assert!((1000..=1500).contains(&there), "{there} samples");
    assert_eq!((got.end, &got.gaps[..]), (Some(there as u64), &[][..]), "the missing end is no gap");
    assert_eq!(got.rest.short, [Short { recording: 0, track: SOUND, left_out: 0 }]);
    assert_eq!(
        got.rest.left_out[0].text,
        format!("The file ends before its sound does: {there} of 4000 samples are there.")
    );
}

#[test]
fn a_damaged_part_is_a_gap_and_the_sound_after_it_keeps_its_place() {
    let values: Vec<i64> = saw(16).step_by(7).take(60_000).collect();
    let mut bytes = written("saw.flac", |path| Clip { rate: 8000, bytes: 2 }.flac(path, &values));
    let whole = Job::new("saw.flac", &bytes).got();
    let middle = bytes.len() / 2;
    bytes[middle..middle + 50].fill(0x55);
    let hurt = Job::new("saw.flac", &bytes).got();
    assert_as_there("saw.flac", &bytes, &hurt);
    assert_eq!((hurt.end, hurt.rest.short.len()), (whole.end, 0));
    let [(at, lost)] = hurt.gaps[..] else {
        panic!("one gap: {:?}", hurt.gaps)
    };
    let (before, after) = (at as usize, (at + lost) as usize);
    assert!(hurt.values[..before] == whole.values[..before], "other samples before the gap");
    assert!(hurt.values[before..] == whole.values[after..], "other samples after the gap");
    let place = format!("missing at {:.3} s: 1 gap, {lost} samples in all", at as f64 / 8000.0);
    assert!(hurt.left_out().iter().any(|text| text.contains(&place)), "{place}: {:?}", hurt.left_out());
}

#[test]
fn a_damaged_packet_of_an_mp4_file_is_a_gap() {
    let whole = Job::new(ALAC_M4A.name, ALAC_M4A.bytes).got();
    let mut bytes = ALAC_M4A.bytes.to_vec();
    // the first packet, which begins after the head of the box of sound
    bytes[44..300].fill(0xff);
    let hurt = Job::new(ALAC_M4A.name, &bytes).got();
    assert_as_there(ALAC_M4A.name, &bytes, &hurt);
    assert_eq!((hurt.end, &hurt.gaps[..]), (whole.end, &[(0, 4096)][..]));
    assert!(hurt.values[..] == whole.values[8192..], "the second packet");
    assert!(hurt.left_out().iter().any(|text| text.contains("at 0.000 s")), "{:?}", hurt.left_out());
}

#[test]
fn a_damaged_mp3_file_keeps_its_length_and_names_the_damage() {
    let mut bytes = LAME_MP3.bytes.to_vec();
    let from = bytes.len() / 3;
    bytes[from..from + 900].fill(0x55);
    let hurt = Job::new(LAME_MP3.name, &bytes).got();
    assert_as_there(LAME_MP3.name, &bytes, &hurt);
    assert_eq!(hurt.end, Some(u64::from(LAME_MP3.samples.get())));
    assert!(!hurt.left_out().is_empty(), "nobody is told");
}

/// No place a file is cut at, and no byte that is wrong, breaks the contract.
#[test]
fn damage_anywhere_is_read_or_refused() {
    for file in [LAME_MP3, ALAC_M4A] {
        let every = file.bytes.len() / 40;
        for at in (0..file.bytes.len()).step_by(every) {
            let mut wrong = file.bytes.to_vec();
            wrong[at] ^= 0x80;
            for (case, bytes) in [("cut", &file.bytes[..at]), ("wrong", &wrong[..])] {
                if let Err(error) = Job::new(file.name, bytes).read() {
                    assert!(!error.starts_with("host:"), "{} {case} at {at}: {error}", file.name);
                    assert!(error.ends_with('.'), "{} {case} at {at}: no sentence: {error}", file.name);
                }
            }
        }
    }
}

#[test]
fn the_picture_and_the_other_sounds_of_a_film_are_named() {
    let got = Job::new(FILM_MP4.name, FILM_MP4.bytes).got();
    let left_out = [
        "The picture of the film is left out.",
        "The file holds more sounds. Only the first is read.",
    ];
    assert_eq!(got.left_out(), left_out);
}

#[test]
fn a_file_that_is_not_read_is_refused_with_the_reason() {
    for (name, bytes) in [
        ("ac3.mp4", AC3_MP4),
        ("frag.mp4", FRAGMENTS_MP4),
        ("a.wav", b"no sound at all"),
        ("a.wav", b""),
    ] {
        let error = Job::new(name, bytes).read().expect_err("it is refused");
        assert!(!error.starts_with("host:") && error.ends_with('.'), "{name}: {error}");
    }
}

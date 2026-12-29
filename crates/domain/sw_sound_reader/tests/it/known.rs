//! Which files the readers take, and by what.

use eventfull_reader_module::api::{HEAD_BYTES_MAX, Sure};
use sw_sound_reader::{FILES, MODULE, RAW, module};
use sw_sound_testkit::files::{AC3_MP4, ALL, COMMON, PLAIN_MP3, TONE_WAV};
use sw_sound_testkit::ogg;

use crate::host::guesses;

#[test]
fn a_sound_is_known_by_its_first_bytes_whatever_its_name() {
    let ogg = [("mono.opus", ogg::MONO_OPUS), ("mono.ogg", ogg::MONO_VORBIS)];
    let files = COMMON.into_iter().chain(ALL).chain([PLAIN_MP3]).map(|file| (file.name, file.bytes));
    for (name, bytes) in files.chain(ogg) {
        for name in [name, "sound", "sound.txt"] {
            let known = guesses(name, bytes);
            let [(reader, sure, why)] = &known[..] else {
                panic!("{name}: {known:?}")
            };
            assert_eq!(reader, FILES, "{name}");
            assert!(matches!(sure, Sure::Sure | Sure::Perhaps), "{name}: {sure:?}, {why}");
            assert!(why.starts_with("The file ") && why.ends_with('.'), "{name}: {why}");
        }
    }
    let known = guesses("a.bin", TONE_WAV.bytes);
    assert_eq!(known[0].1, Sure::Sure);
    assert_eq!(known[0].2, "The file begins as WAV files do: 8 kHz · 16-bit · 2 channels.");
}

#[test]
fn an_ending_alone_makes_no_sound() {
    let text = "A text about sound.\n".repeat(HEAD_BYTES_MAX / 20 + 1);
    for name in ["a.wav", "a.mp3", "a.flac", "a.m4a", "a.txt"] {
        assert_eq!(guesses(name, text.as_bytes()), [], "{name}");
        assert_eq!(guesses(name, b""), [], "{name}, empty");
    }
}

#[test]
fn a_sound_that_is_not_read_is_named_with_the_reason() {
    let known = guesses("ac3.mp4", AC3_MP4);
    let [(reader, Sure::No, why)] = &known[..] else {
        panic!("{known:?}")
    };
    assert_eq!(reader, FILES);
    assert!(why.contains(", but "), "{why}");
}

#[test]
fn raw_samples_are_offered_by_their_ending_only() {
    let samples: Vec<u8> = (0..4000i16).flat_map(|n| (n % 100).to_le_bytes()).collect();
    for name in ["a.raw", "a.PCM"] {
        let known = guesses(name, &samples);
        let [(reader, Sure::Perhaps, _)] = &known[..] else {
            panic!("{name}: {known:?}")
        };
        assert_eq!(reader, RAW, "{name}");
    }
    assert_eq!(guesses("a.bin", &samples), []);
    let known = guesses("a.raw", TONE_WAV.bytes);
    assert_eq!(
        known.iter().map(|(reader, ..)| &reader[..]).collect::<Vec<_>>(),
        [FILES],
        "a WAV file is no raw samples"
    );
}

#[test]
fn the_module_says_what_an_app_accepts() {
    let module = module();
    let readers = module.readers().readers;
    assert_eq!(readers.iter().map(|info| &info.id[..]).collect::<Vec<_>>(), [FILES, RAW]);
    assert!(readers[0].settings.is_empty());
    assert_eq!(readers[1].settings, [format!("{MODULE}.raw")]);
    assert!(readers[1].signatures.is_empty(), "raw samples have none");
    for file in COMMON.into_iter().chain(ALL) {
        let is_there = |at: u32, bytes: &[u8]| file.bytes.get(at as usize..).is_some_and(|rest| rest.starts_with(bytes));
        let is_signed = readers[0].signatures.iter().any(|own| is_there(own.at, &own.bytes));
        assert!(is_signed || file.container == "mp3", "{}: no signature", file.name);
        let extension = file.name.rsplit_once('.').expect("an extension").1;
        assert!(readers[0].extensions.iter().any(|own| own == extension), "{}", file.name);
    }
    let shape = module.shape().expect("the settings have a model");
    assert_eq!(shape.groups.len(), 1);
}

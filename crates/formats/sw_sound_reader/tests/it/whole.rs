//! Whole files: every sample as `SoundFile` gives it, however the bytes and the samples are cut.

use eventfull_reader_module::api::{Amount, RestOwned};
use eventfull_reader_module::tables::NoteLevel;
use sw_sound_testkit::files::{ALL, COMMON, FILM_MP4, PLAIN_MP3};
use sw_sound_testkit::{Clip, ogg, saw};

use crate::direct::{open, read, written};
use crate::host::{Got, Job};

/// Checks that `got` has all that the file `bytes` gives by itself.
fn assert_same(name: &str, bytes: &[u8], got: &Got) {
    let direct = read(&mut open(name, bytes));
    assert_eq!(got.gaps, direct.gaps, "{name}: other gaps");
    assert_eq!(got.values.len(), direct.values.len(), "{name}: other length");
    assert!(got.values == direct.values, "{name}: other samples");
    assert_eq!(got.end, Some(got.samples()), "{name}: the track ended");
}

#[test]
fn every_format_gives_the_samples_of_its_file() {
    for file in COMMON.into_iter().chain(ALL) {
        let got = Job::new(file.name, file.bytes).got();
        assert_same(file.name, file.bytes, &got);
        let [recording] = &got.found.recordings[..] else {
            panic!("{}: one recording", file.name)
        };
        assert_eq!(recording.name, file.name);
        assert_eq!(recording.tracks.len(), 1, "{}", file.name);
        assert_eq!(recording.tracks[0].amount, Some(Amount::Stated(file.samples.get().into())), "{}", file.name);
        assert_eq!(got.channels(), usize::from(file.channels), "{}", file.name);
        assert_eq!(got.rest, RestOwned::default(), "{}: nothing is left out late", file.name);
        if file.name != FILM_MP4.name {
            assert!(got.found.left_out.is_empty() && got.found.notes.is_empty(), "{}: {:?}", file.name, got.found);
        }
    }
}

#[test]
fn ogg_files_give_the_samples_of_their_file() {
    let clips = [
        ("mono.opus", ogg::MONO_OPUS),
        ("stereo.opus", ogg::STEREO_OPUS),
        ("long.opus", ogg::LONG_OPUS),
        ("mono.ogg", ogg::MONO_VORBIS),
        ("long.ogg", ogg::LONG_VORBIS),
        ("six.ogg", ogg::SIX_VORBIS),
    ];
    for (name, bytes) in clips {
        assert_same(name, bytes, &Job::new(name, bytes).got());
    }
}

#[test]
fn a_file_that_does_not_say_its_length_gives_about_how_much() {
    let got = Job::new(PLAIN_MP3.name, PLAIN_MP3.bytes).got();
    assert_same(PLAIN_MP3.name, PLAIN_MP3.bytes, &got);
    let about = open(PLAIN_MP3.name, PLAIN_MP3.bytes).samples_about().expect("its frames are of one length");
    assert_eq!(got.found.recordings[0].tracks[0].amount, Some(Amount::About(about.get())));
    let [note] = &got.found.notes[..] else {
        panic!("one note: {:?}", got.found.notes)
    };
    assert_eq!(note.level, NoteLevel::Told);
    assert!(note.text.contains("silence"), "{}", note.text);
}

/// Bytes that fill more than the blocks a job keeps, and frames so small that the module waits again and again.
#[test]
fn a_long_file_is_the_same_for_every_frame_and_window() {
    const BLOCK_LEN: u32 = 256 << 10;
    let values: Vec<i64> = saw(16).take(800_000).collect();
    let clip = Clip { rate: 48_000, bytes: 2 };
    let files = [
        ("long.wav", written("long.wav", |path| clip.wav_channels(path, 2, &values))),
        ("long.flac", written("long.flac", |path| clip.flac(path, &values))),
    ];
    for (name, bytes) in &files {
        assert!(bytes.len() > 5 * BLOCK_LEN as usize, "more than the four blocks that are kept");
        let mut first = None;
        for (window, frame) in [(8, 64 << 10), (1, 64 << 10), (64, 5000), (3, 2000)] {
            let job = Job { window, frame, ..Job::new(name, bytes) };
            let (got, asks) = job.read().unwrap_or_else(|e| panic!("{name}, {window} frames of {frame}: {e}"));
            assert!(asks.iter().all(|ask| ask.len <= BLOCK_LEN), "{name}: more than a block at once");
            let asked: u64 = asks.iter().map(|ask| u64::from(ask.len)).sum();
            assert!(asked < bytes.len() as u64 * 3 / 2, "{name}: {asked} bytes asked for of {}", bytes.len());
            let first = first.get_or_insert_with(|| {
                assert_same(name, bytes, &got);
                got.clone()
            });
            assert!(*first == got, "{name}, {window} frames of {frame}: another result");
        }
    }
}

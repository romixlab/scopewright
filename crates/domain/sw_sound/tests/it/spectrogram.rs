//! The spectrogram of a sound track, computed in batches into a run of the same store (TL-10).

use super::{RATE, START, wav};
use eventfull_store::RunOptions;
use sw_capture::Captures;
use sw_sound::{EngineKind, SoundError, SoundFile, Spectrogram, SpectrogramSettings, SpectrogramThreads, write};
use ww_si::Count;

/// The sine's period in samples: 12 kHz at [super::RATE].
const PERIOD: u32 = 16;
/// The FFT's points; the sine falls on bin `FFT / PERIOD`.
const FFT: u32 = 1024;

/// A sine of 12 kHz, half the full scale of 16 bits.
pub(crate) fn sine(samples: u32) -> Vec<i64> {
    (0..samples)
        .map(|k| {
            let phase = std::f64::consts::TAU * f64::from(k % PERIOD) / f64::from(PERIOD);
            #[expect(clippy::cast_possible_truncation, reason = "at most half the full scale of 16 bits")]
            let v = (16_384.0 * phase.sin()).round() as i64;
            v
        })
        .collect()
}

/// The bin of the largest cell of grid track `track` of `run`, whose cells are levels in steps of 0.1 dB
/// (`Precision::DEFAULT`). Every block must read: a block of another element type is passed over, not an error.
fn peak(captures: &Captures, run: eventfull_core::RunId, track: eventfull_core::TrackId) -> (u32, u64) {
    let held = captures.store().read_run(run).expect("the result reads");
    let chain = held.chain_of(track);
    let index = chain.grid_index(track).expect("a grid");
    let bins = FFT / 2 + 1;
    let (mut best, mut at, mut steps) = (i16::MIN, 0, 0u64);
    let visit = chain
        .grid_cells::<i16>(&index, i64::MIN..i64::MAX, &[0..bins], 0, |c| {
            let eventfull_store::read::GridValues::Cells(values) = c.values else {
                return;
            };
            let range = c.cells.first().expect("one axis").clone();
            steps = steps.max(c.first_item + c.count);
            for row in values.chunks(range.len().max(1)) {
                for (bin, v) in range.clone().zip(row) {
                    if *v > best {
                        (best, at) = (*v, bin);
                    }
                }
            }
        })
        .expect("the cells read");
    assert_eq!(visit.unread, 0, "every block reads: {:?}", visit.first_unread);
    assert!(visit.blocks > 0, "blocks read");
    (at, steps)
}

/// A 12 kHz sine reads as a lane of steps whose largest bin is 12 kHz, written over batches and shown as it grows.
#[test]
fn a_sine_peaks_at_its_bin_over_batches() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples = RATE / 8;
    let path = wav(dir.path(), "sine.wav", 2, &sine(samples));
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let input = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "sine.wav", START).expect("the clip written");
    capture.close().expect("the run closed");

    let settings = SpectrogramSettings {
        engine: EngineKind::RustFft,
        ..SpectrogramSettings::stft(FFT, FFT / 2)
    };
    let options = RunOptions { nonce: 2, ..RunOptions::deterministic() };
    let threads = SpectrogramThreads::new(2).expect("a pool of 2 threads");
    let begun = Spectrogram::begin(&captures, (input, opened.track), (settings, options), (None, threads));
    let mut spectrogram = begun.expect("begun");
    assert_eq!(spectrogram.track(), None, "no track before a step");
    let mut batches = 0;
    loop {
        let read = spectrogram.step(Count::new(4096)).expect("a batch");
        assert_eq!(read.total.get(), u64::from(samples), "every sample of the clip");
        batches += 1;
        if read.is_done() {
            break;
        }
    }
    assert!(batches > 1, "read in batches: {batches}");
    let (run, track) = (spectrogram.run(), spectrogram.track().expect("a grid track"));
    let shown = captures.store().snapshot().expect("a snapshot");
    assert!(shown.layers.get(&track).is_some_and(|l| l.iter().any(|l| l.run == run)), "shown while it grows");
    spectrogram.finish().expect("closed");
    let (bin, steps) = peak(&captures, run, track);
    assert_eq!(bin, FFT / PERIOD, "the sine's bin");
    assert_eq!(steps, u64::from((samples - FFT) / (FFT / 2) + 1), "a step every half FFT");
}

/// A clip shorter than one frame read whole shows a grid track without a time step, its note saying why.
#[test]
fn a_clip_shorter_than_one_frame_shows_an_empty_track_with_a_note() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "click.wav", 2, &sine(FFT / 4));
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let input = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "click.wav", START).expect("the clip written");
    capture.close().expect("the run closed");

    let settings = SpectrogramSettings {
        engine: EngineKind::RustFft,
        ..SpectrogramSettings::stft(FFT, FFT / 2)
    };
    let options = RunOptions { nonce: 2, ..RunOptions::deterministic() };
    let threads = SpectrogramThreads::new(2).expect("a pool of 2 threads");
    let begun = Spectrogram::begin(&captures, (input, opened.track), (settings, options), (None, threads));
    let mut spectrogram = begun.expect("begun");
    while !spectrogram.step(Count::new(4096)).expect("a batch").is_done() {}
    assert_eq!(spectrogram.track(), None, "no time step, no track while it reads");
    let run = spectrogram.run();
    spectrogram.finish().expect("closed");
    let described = captures.store().described(run).expect("the result described");
    let (track, note) = described.track_notes.iter().next().expect("a note on the result's track");
    assert_eq!(note.text, "shorter than one frame: 256 of 1024 samples");
    let shown = captures.store().snapshot().expect("a snapshot");
    assert!(shown.layers.get(track).is_some_and(|l| l.iter().any(|l| l.run == run)), "the empty track shown");
    let held = captures.store().read_run(run).expect("the result reads");
    let index = held.chain_of(*track).grid_index(*track).expect("a grid");
    assert_eq!(index.items().end, 0, "no time step");
}

/// Settings the producer refuses are refused before a run begins.
#[test]
fn refused_settings_begin_no_run() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "sine.wav", 2, &sine(4096));
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let input = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "sine.wav", START).expect("the clip written");
    capture.close().expect("the run closed");
    let settings = SpectrogramSettings::stft(1000, 1000);
    let begun = Spectrogram::begin(
        &captures,
        (input, opened.track),
        (settings, RunOptions::deterministic()),
        (None, SpectrogramThreads::caller()),
    );
    assert!(matches!(begun, Err(SoundError::Spectrogram(_))), "{begun:?}");
}

/// Every cell of grid track `track` of `run`, in the order the store reads them.
fn cells(captures: &Captures, run: eventfull_core::RunId, track: eventfull_core::TrackId) -> Vec<i16> {
    let held = captures.store().read_run(run).expect("the result reads");
    let chain = held.chain_of(track);
    let index = chain.grid_index(track).expect("a grid");
    let mut all = Vec::new();
    chain
        .grid_cells::<i16>(&index, i64::MIN..i64::MAX, &[0..FFT / 2 + 1], 0, |c| {
            if let eventfull_store::read::GridValues::Cells(values) = c.values {
                all.extend_from_slice(values);
            }
        })
        .expect("the cells read");
    all
}

/// The sine's spectrogram on `threads` worker threads, read whole: its cells.
fn sine_on(threads: usize) -> Vec<i16> {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "sine.wav", 2, &sine(RATE / 8));
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let input = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "sine.wav", START).expect("the clip written");
    capture.close().expect("the run closed");
    let settings = SpectrogramSettings {
        engine: EngineKind::RustFft,
        ..SpectrogramSettings::stft(FFT, FFT / 2)
    };
    let options = RunOptions { nonce: 2, ..RunOptions::deterministic() };
    let threads = SpectrogramThreads::new(threads).expect("a pool of that many threads");
    let mut spectrogram = Spectrogram::begin(&captures, (input, opened.track), (settings, options), (None, threads)).expect("begun");
    while !spectrogram.step(Count::new(4096)).expect("a batch").is_done() {}
    let (run, track) = (spectrogram.run(), spectrogram.track().expect("a grid track"));
    spectrogram.finish().expect("closed");
    cells(&captures, run, track)
}

/// The threads asked start as the producer's pool: one thread or three compute the same cells, bit for bit.
#[test]
fn one_thread_or_three_compute_the_same_cells() {
    let one = sine_on(1);
    assert!(!one.is_empty(), "cells written");
    assert_eq!(one, sine_on(3), "the pool's size changes no cell");
}

/// The bin a spectrogram of `channel` of a stereo clip peaks at: a sine of [PERIOD] on the left, of twice that period
/// on the right.
fn stereo_peak(channel: u32) -> u32 {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples = RATE / 8;
    let left = sine(samples);
    let right = sine(samples * 2);
    let frames: Vec<i64> = (0..samples as usize).flat_map(|k| [left[k], right[2 * k]]).collect();
    let path = dir.path().join("stereo.wav");
    sw_sound_testkit::Clip { rate: RATE, bytes: 2 }
        .wav_channels(&path, 2, &frames)
        .expect("the clip written");
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let input = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "stereo.wav", START).expect("the clip written");
    capture.close().expect("the run closed");
    let settings = SpectrogramSettings {
        engine: EngineKind::RustFft,
        channel,
        ..SpectrogramSettings::stft(FFT, FFT / 2)
    };
    let options = RunOptions { nonce: 2, ..RunOptions::deterministic() };
    let threads = SpectrogramThreads::new(2).expect("a pool of 2 threads");
    let begun = Spectrogram::begin(&captures, (input, opened.track), (settings, options), (None, threads));
    let mut spectrogram = begun.expect("begun");
    while !spectrogram.step(Count::new(4096)).expect("a batch").is_done() {}
    let (run, track) = (spectrogram.run(), spectrogram.track().expect("a grid track"));
    spectrogram.finish().expect("closed");
    peak(&captures, run, track).0
}

#[test]
fn a_stereo_spectrogram_reads_one_channel() {
    assert_eq!(stereo_peak(0), FFT / PERIOD, "the left sine");
    assert_eq!(stereo_peak(1), FFT / PERIOD * 2, "the right sine");
}

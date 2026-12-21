//! The spectrum of a span of a sound track, averaged over its frames (TL-291).

use super::{RATE, START, spectrogram::sine, wav};
use eventfull_time::{Tick, TickSpan};
use sw_capture::Captures;
use sw_sound::{SoundFile, SpectrumSettings, spectrum, write};
use ww_si::Count;

/// Past the samples it may read, a span is read in pieces: no more than allowed, the span whole, the tone at its bin.
#[test]
fn a_span_past_the_samples_allowed_is_read_in_part_and_says_how_much() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "sine.wav", 2, &sine(RATE));
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let track = write(&mut capture, &mut file, "sine.wav", START).expect("the clip written").track;
    capture.close().expect("the run closed");
    let span = TickSpan::new(START, Tick(START.0 + 1_000_000_000)).expect("in order");
    let settings = |max| SpectrumSettings { samples_max: Count::new(max), ..SpectrumSettings::default() };
    let whole = spectrum(&captures, (run, track), span, settings(u64::from(RATE))).expect("computed");
    let part = spectrum(&captures, (run, track), span, settings(65_536)).expect("computed");
    assert_eq!(whole.samples, whole.held);
    assert_eq!((part.held, part.span), (whole.held, whole.span));
    assert!((49_000..=65_536).contains(&part.samples.get()), "{:?}", part.samples);
    let peak = |of: &sw_sound::Spectrum| of.peak(0).expect("a peak");
    assert_eq!(peak(&part).0, peak(&whole).0, "the same bin");
    assert!((peak(&part).1 / peak(&whole).1 - 1.0).abs() < 0.01, "the same level");
}

//! Sound files written on a track of a capture and read back from the store as sound.

use core::ops::ControlFlow;
use eventfull_sound::{SoundRead, SoundShape, SoundStream};
use eventfull_time::{Tick, TickSpan};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use sw_capture::Captures;
use sw_sound::{Encoding, Opened, SoundError, SoundFile, Stored, TrackSound, write, write_paced};
use sw_sound_testkit::Clip;

mod events;
mod lane;
mod ogg;
mod spectrogram;
mod spectrum;
mod take;
mod timeline;

/// The rate of the clips: that of the recordings this reads.
const RATE: u32 = 192_000;
/// Samples in a clip: a quarter of a second.
const SAMPLES: u32 = 48_000;
/// Where the clips start on the host clock.
const START: Tick = Tick(3_000_000_000);

/// A mono PCM WAV file of `samples`, each `bytes` wide, at [RATE].
fn wav(dir: &Path, name: &str, bytes: u16, samples: &[i64]) -> PathBuf {
    let path = dir.join(name);
    Clip { rate: RATE, bytes }.wav(&path, samples).expect("the clip written");
    path
}

/// A sawtooth of [SAMPLES] over the full scale of `bits`.
fn saw(bits: u32) -> Vec<i64> {
    let samples = usize::try_from(SAMPLES).expect("a clip's samples fit memory");
    sw_sound_testkit::saw(bits).take(samples).collect()
}

/// The clip at `path` written on a run of a store in memory, the run closed; with the track's sound read back.
fn written(path: &Path) -> (Opened, TrackSound) {
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let mut file = SoundFile::open_path(path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "clip.wav", START).expect("the clip written");
    capture.close().expect("the run closed");
    let sound = TrackSound::open(&captures, run, opened.track).expect("the track reads as sound");
    (opened, sound)
}

/// Every sample of `sound` over its own span.
fn all(sound: &mut TrackSound) -> Vec<f32> {
    let shape = sound.info().shape();
    let mut stream = sound.sound(sound.span(), shape).expect("a stream");
    let mut out = Vec::new();
    let mut buf = vec![0.0; 5000];
    loop {
        let n = stream.read(&mut buf).expect("a read");
        if n == 0 {
            return out;
        }
        out.extend_from_slice(buf.get(..n).expect("n fits"));
    }
}

/// A 16-bit and a 32-bit clip at 192 kHz read back sample for sample, at full scale 1, where they were put.
#[test]
fn a_16_and_a_32_bit_clip_read_back_sample_for_sample() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    for (bits, encoding) in [(16, Encoding::Int16), (32, Encoding::Int32)] {
        let samples = saw(bits);
        let path = wav(dir.path(), &format!("{bits}.wav"), u16::try_from(bits / 8).expect("2 or 4"), &samples);
        let (opened, mut sound) = written(&path);
        assert_eq!(opened.encoding, encoding, "{bits} bits");
        assert_eq!(opened.span, TickSpan::new(START, Tick(START.0 + 250_000_000)).expect("a span"), "{bits} bits");
        assert_eq!(sound.span(), opened.span, "the track stands where the file was put");
        assert_eq!(sound.info().rate.get(), RATE, "its own rate");
        let read = all(&mut sound);
        assert_eq!(read.len(), samples.len(), "{bits} bits: every sample");
        let full = 2f64.powi(i32::try_from(bits).expect("small") - 1);
        for (k, (got, want)) in read.iter().zip(&samples).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "the samples of a test clip")]
            let want = (*want as f64 / full) as f32;
            assert!((got - want).abs() <= f32::EPSILON, "{bits} bits, sample {k}: {got} for {want}");
        }
    }
}

/// A span that starts before the track gives silence up to its first sample, then the samples.
#[test]
fn a_span_before_the_track_starts_with_silence() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "16.wav", 2, &vec![16_384; 1920]);
    let (_, mut sound) = written(&path);
    let shape = sound.info().shape();
    // 1920 samples at 192 kHz are 10 ms; ask from 5 ms before to 5 ms after the start.
    let span = TickSpan::new(Tick(START.0 - 5_000_000), Tick(START.0 + 5_000_000)).expect("a span");
    let mut stream = sound.sound(span, shape).expect("a stream");
    assert_eq!(stream.start(), Tick(START.0 - 5_000_000), "from the span's start");
    let mut buf = vec![1.0; 4000];
    let n = stream.read(&mut buf).expect("a read");
    assert_eq!(n, 1920, "10 ms of samples");
    assert!(buf.get(..960).expect("fits").iter().all(|v| *v == 0.0), "silence before the track");
    assert!(buf.get(960..1920).expect("fits").iter().all(|v| *v == 0.5), "then the samples");
    assert_eq!(stream.read(&mut buf).expect("a read"), 0, "the span ends");
}

/// Sound is given only at the track's own shape; the player reshapes it.
#[test]
fn another_shape_is_refused() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "16.wav", 2, &[0; 64]);
    let (_, mut sound) = written(&path);
    let other = SoundShape {
        rate: NonZeroU32::new(48_000).expect("not 0"),
        channels: NonZeroU16::MIN,
    };
    assert!(matches!(sound.sound(sound.span(), other), Err(SoundError::Shape)), "refused");
}

/// The sound under a tick is the file's track whose span holds it; before its first sample or at its end there is none.
#[test]
fn the_sound_under_a_tick_is_the_files_track_that_holds_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = wav(dir.path(), "16.wav", 2, &[0; 1920]);
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let opened = write(&mut capture, &mut file, "clip.wav", START).expect("the clip written");
    capture.close().expect("the run closed");
    let inside = TrackSound::at(&captures, Tick(START.0 + 5_000_000)).expect("a read").expect("the clip is there");
    assert_eq!(inside.track(), opened.track, "the clip's track");
    assert_eq!(inside.span(), opened.span, "its span");
    assert!(TrackSound::at(&captures, Tick(START.0 - 1)).expect("a read").is_none(), "nothing before it");
    assert!(TrackSound::at(&captures, opened.span.end()).expect("a read").is_none(), "nothing at its end");
}

/// A Broadcast WAV file says the time it was made; a plain one and a FLAC-less path say none.
#[test]
fn a_broadcast_wav_says_when_it_was_made() {
    let dir = tempfile::tempdir().expect("a folder");
    let clip = Clip { rate: RATE, bytes: 2 };
    let bwf = dir.path().join("bwf.wav");
    clip.bwf(&bwf, &saw(16), ("2026-12-17", "13:25:00")).expect("the clip written");
    let plain = wav(dir.path(), "plain.wav", 2, &saw(16));
    assert_eq!(sw_sound::origination(&bwf).map(|t| t.get()), Some(1_797_513_900_000_000_000));
    assert_eq!(sw_sound::origination(&plain), None, "no bext chunk");
    assert_eq!(sw_sound::origination(&dir.path().join("absent.wav")), None);
    SoundFile::open_path(&bwf).expect("a file with a bext chunk still reads as sound");
}

/// Each sound file says when it was made and what says so: a `bext` before an `ICRD`, a FLAC `DATE` tag, else the
/// time it was modified (FILE-4).
#[test]
fn a_sound_file_says_when_it_was_made_and_what_says_so() {
    use sw_sound::MadeSource;
    let dir = tempfile::tempdir().expect("a folder");
    let clip = Clip { rate: RATE, bytes: 2 };
    let secs = |path: &std::path::Path| sw_sound::made(path).map(|(at, source)| (at.get() / 1_000_000_000, source));
    let bwf = dir.path().join("bwf.wav");
    clip.bwf(&bwf, &saw(16), ("2026-12-17", "13:25:00")).expect("written");
    assert_eq!(secs(&bwf), Some((1_797_513_900, MadeSource::Bext)));
    let info = dir.path().join("info.wav");
    clip.wav_created(&info, &[0; 64], "2026-12-17").expect("written");
    assert_eq!(secs(&info), Some((1_797_465_600, MadeSource::ListInfo)), "a date alone at midnight");
    SoundFile::open_path(&info).expect("a file with a LIST chunk still reads as sound");
    let flac = dir.path().join("dated.flac");
    clip.flac_dated(&flac, &[0; 64], "2026-12-17T13:25:00").expect("written");
    assert_eq!(secs(&flac), Some((1_797_513_900, MadeSource::FlacTag)));
    SoundFile::open_path(&flac).expect("a FLAC file with tags still reads as sound");
    let plain = wav(dir.path(), "plain.wav", 2, &[0; 64]);
    assert_eq!(secs(&plain).map(|(_, source)| source), Some(MadeSource::Modified));
    assert_eq!(sw_sound::header_made(&plain), None, "no header time");
    assert_eq!(sw_sound::made(&dir.path().join("absent.wav")), None);
}

/// Zero is not a time: a header or a modified time at the zero of an unset clock (1970, 1980) counts as no date, and
/// the next source is asked.
#[test]
fn a_time_at_a_clocks_zero_is_no_date() {
    use std::time::{Duration, UNIX_EPOCH};
    use sw_sound::MadeSource;
    let dir = tempfile::tempdir().expect("a folder");
    let clip = Clip { rate: RATE, bytes: 2 };
    let at_zero = |path: &Path, since: u64| {
        let file = std::fs::File::options().write(true).open(path).expect("opened");
        file.set_modified(UNIX_EPOCH + Duration::from_secs(since)).expect("its time is set");
    };
    let bwf = dir.path().join("bwf.wav");
    clip.bwf(&bwf, &saw(16), ("1970-01-01", "00:00:07")).expect("written");
    assert_eq!(sw_sound::origination(&bwf), None, "a bext at the Unix epoch");
    assert_eq!(
        sw_sound::made(&bwf).map(|(_, source)| source),
        Some(MadeSource::Modified),
        "the modified time is asked next"
    );
    let fat = dir.path().join("fat.wav");
    clip.wav_created(&fat, &[0; 64], "1980-01-01").expect("written");
    at_zero(&fat, 315_532_800);
    assert_eq!(sw_sound::made(&fat), None, "an ICRD and a modified time at FAT's zero");
    let flac = dir.path().join("zero.flac");
    clip.flac_dated(&flac, &[0; 64], "1970-01-03T05:00:00").expect("written");
    at_zero(&flac, 0);
    assert_eq!(sw_sound::made(&flac), None, "a FLAC DATE days past the epoch and a modified time at it");
    let dated = dir.path().join("dated.wav");
    clip.wav_created(&dated, &[0; 64], "1981-01-01").expect("written");
    assert_eq!(sw_sound::made(&dated).map(|(at, _)| at), Some(sw_items::tape::DATED_FROM), "the first date");
}

/// A 16-bit and a 24-bit FLAC clip, long enough for frame numbers of two bytes, read back sample for sample.
#[test]
fn a_flac_clip_reads_back_sample_for_sample() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    for (bits, encoding) in [(16, Encoding::Int16), (24, Encoding::Int24)] {
        let samples: Vec<i64> = sw_sound_testkit::saw(bits).take(600_000).collect();
        let path = dir.path().join(format!("{bits}.flac"));
        let width = u16::try_from(bits / 8).expect("2 or 3");
        Clip { rate: RATE, bytes: width }.flac(&path, &samples).expect("the clip written");
        let (opened, mut sound) = written(&path);
        assert_eq!(opened.encoding, encoding, "{bits} bits");
        let read = all(&mut sound);
        assert_eq!(read.len(), samples.len(), "{bits} bits: every sample");
        let full = 2f64.powi(i32::try_from(bits).expect("small") - 1);
        for (k, (got, want)) in read.iter().zip(&samples).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "the samples of a test clip")]
            let want = (*want as f64 / full) as f32;
            assert!((got - want).abs() <= f32::EPSILON, "{bits} bits, sample {k}: {got} for {want}");
        }
    }
}

/// The header of a FLAC or WAV clip says how many samples it holds and so the bytes its track takes: 16-bit samples
/// as two bytes, 24-bit as four.
#[test]
fn a_clips_header_says_the_bytes_its_track_takes() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples = saw(16);
    let flac = dir.path().join("16.flac");
    Clip { rate: RATE, bytes: 2 }.flac(&flac, &samples).expect("the clip written");
    let wide = dir.path().join("24.flac");
    Clip { rate: RATE, bytes: 3 }.flac(&wide, &saw(24)).expect("the clip written");
    let wav = wav(dir.path(), "16.wav", 2, &samples);
    for (path, width) in [(&flac, 2), (&wide, 4), (&wav, 2)] {
        let file = SoundFile::open_path(path).expect("the clip opens");
        assert_eq!(sw_sound::samples(&file).map(|n| n.get()), Some(u64::from(SAMPLES)), "{}", path.display());
        assert_eq!(
            sw_sound::stored_bytes(&file, Stored::of(file.encoding())).map(|n| n.get()),
            Some(u64::from(SAMPLES) * width),
            "{}",
            path.display()
        );
    }
}

/// A paced write tells how far it got after each block, and stops where its pace breaks, keeping what it wrote.
#[test]
fn a_paced_write_tells_its_progress_and_stops_when_told() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("16.flac");
    Clip { rate: RATE, bytes: 2 }.flac(&path, &saw(16)).expect("the clip written");
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut told = Vec::new();
    let mut capture = captures.begin(1).expect("a run");
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    write_paced(&mut capture, &mut file, ("clip.flac", START, Stored::I16), &mut |written| {
        told.push(written.get());
        ControlFlow::Continue(())
    })
    .expect("the clip written");
    assert!(told.is_sorted() && told.len() > 1, "it rises, block by block: {told:?}");
    assert_eq!(told.last(), Some(&u64::from(SAMPLES)), "to the end");

    capture.close().expect("the run closed");
    let mut capture = captures.begin(2).expect("a second run");
    let mut file = SoundFile::open_path(&path).expect("the clip opens");
    let mut blocks = 0;
    let stopped = write_paced(&mut capture, &mut file, ("clip.flac", START, Stored::I16), &mut |_| {
        blocks += 1;
        if blocks == 2 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert!(matches!(stopped, Err(SoundError::Stopped)), "{stopped:?}");
    assert_eq!(blocks, 2, "it stopped at the break");
}

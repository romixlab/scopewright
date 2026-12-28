//! Opus and Vorbis files written on a track and read back as sound.

use crate::{START, all, written};
use core::error::Error as _;
use eventfull_time::Tick;
use std::io::Cursor;
use std::path::PathBuf;
use sw_sound::{Encoding, SoundError, SoundRead as _};
use sw_sound_files::SoundFile;
use sw_sound_testkit::ogg;

/// `bytes` as the file `name` in `dir`.
fn put(dir: &std::path::Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("written");
    path
}

#[test]
fn an_opus_file_reads_back_at_its_rate_and_length() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (opened, mut sound) = written(&put(dir.path(), "tone.opus", ogg::STEREO_OPUS));
    assert_eq!(opened.encoding, Encoding::Float32);
    assert_eq!(
        (opened.span.start(), opened.span.end()),
        (START, Tick(START.0 + 250_000_000)),
        "a quarter of a second"
    );
    assert_eq!((sound.info().rate.get(), sound.info().channels.get()), (48_000, 2));
    let samples = all(&mut sound);
    assert_eq!(samples.len(), 2 * usize::try_from(ogg::OPUS_SAMPLES.get()).expect("small"));
    let peak = samples.iter().step_by(2).fold(0f32, |peak, value| peak.max(value.abs()));
    assert!((peak - 0.5).abs() < 0.05, "the tone of the left side: {peak}");
}

/// A page lost in the middle becomes silence of its length, so the sound after it keeps its time.
#[test]
fn a_lost_page_is_written_as_silence() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut bytes = ogg::LONG_OPUS.to_vec();
    let page = *ogg::pages(ogg::LONG_OPUS).get(7).expect("a page of sound");
    *bytes.get_mut(page + 100).expect("within the page") ^= 1;
    let (_, mut sound) = written(&put(dir.path(), "damaged.opus", &bytes));
    let samples = all(&mut sound);
    assert_eq!(samples.len(), usize::try_from(ogg::LONG_OPUS_SAMPLES.get()).expect("small"));
    // the page before ends at 48 000 of the file's own count, 312 of them the pre-skip
    let hole = samples.get(48_000 - 312..57_600 - 312).expect("within the sound");
    assert!(hole.iter().all(|value| *value == 0.0), "silence");
    assert!(
        samples.get(57_600..67_000).expect("within the sound").iter().any(|value| value.abs() > 0.3),
        "sound again"
    );
}

#[test]
fn a_sound_opens_from_memory_and_says_what_is_missing_once_read() {
    let last = *ogg::pages(ogg::LONG_OPUS).last().expect("pages");
    let whole = SoundFile::open(Box::new(Cursor::new(ogg::LONG_OPUS)), None).expect("it opens");
    assert_eq!(whole.missing(), None);
    let details = whole.details();
    assert_eq!((details.container, details.codec, details.bits), ("ogg", "opus", None));

    let dir = tempfile::tempdir().expect("a scratch folder");
    let cut = put(dir.path(), "cut.opus", ogg::LONG_OPUS.get(..last).expect("within the file"));
    let captures = sw_capture::Captures::in_memory(sw_capture::SessionClock::new([7; 16], sw_capture::Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let mut file = sw_sound::open_path(&cut).expect("a cut file opens");
    sw_sound::write(&mut capture, &mut file, "cut.opus", START).expect("its good part is written");
    assert_eq!(file.missing().as_deref(), Some("its end may be missing"));
}

#[test]
fn a_refused_file_says_why() {
    let refused = SoundFile::open(Box::new(Cursor::new(ogg::FLAC)), Some("oga")).expect_err("refused");
    let refused = SoundError::from(refused);
    assert!(matches!(refused, SoundError::File(_)));
    assert!(refused.source().is_some(), "with its cause");
    assert_eq!(
        refused.to_string(),
        "the sound file could not be read: the Ogg file holds FLAC; only Opus and Vorbis open"
    );
}

//! What a file says of itself: when it was made, its tags, and how its track is defined.

use eventfull_reader_module::api::{ABOUT_BYTES_MAX, DateTime, StartOwned};
use eventfull_reader_module::tables::NoteLevel;
use eventfull_time::{ClockOrigin, Tick};
use sw_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE};
use sw_items::sound::SoundSourceOwned;
use sw_sound_files::source::{source, source_item};
use sw_sound_testkit::Clip;
use sw_sound_testkit::files::{ALAC24_M4A, LAME_MP3, TONE_WAV, TONE32_CAF};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_si::{Days, Nanos};
use ww_tape::samples::Scalar;
use ww_tape::{Element, ElementDesc, ItemsOwned, Magnitude, TrackKindOwned};

use crate::direct::{open, written};
use crate::host::Job;

const CLIP: Clip = Clip { rate: 8000, bytes: 2 };
/// 2026-12-17 as days since 1970-01-01.
const DAY: i32 = 20_804;

/// The start of the file `bytes`, and whether a note doubts it.
fn start(name: &str, bytes: &[u8]) -> (Option<StartOwned>, bool) {
    let found = Job::new(name, bytes).got().found;
    let is_doubtful = found.notes.iter().any(|note| note.level == NoteLevel::Doubtful);
    (found.recordings[0].start.clone(), is_doubtful)
}

fn local(seconds: u64) -> Option<StartOwned> {
    let date_time = DateTime { day: Days::new(DAY), time: Nanos::new(seconds * 1_000_000_000) };
    Some(StartOwned::Local { date_time, zone: None })
}

#[test]
fn a_start_with_a_zone_is_a_moment() {
    let at = i64::from(DAY) * 86_400 + 48_300;
    let utc = Some(StartOwned::Utc {
        at: Tick(at * 1_000_000_000),
        known_to: Nanos::new(1_000_000_000),
    });
    for made in ["2026-12-17T13:25:00Z", "2026-12-17T14:25:00+01:00"] {
        let bytes = written("a.flac", |path| CLIP.flac_dated(path, &[1; 100], made));
        assert_eq!(start("a.flac", &bytes), (utc.clone(), false), "{made}");
    }
}

#[test]
fn a_start_without_a_zone_stays_without_one() {
    let bwf = written("a.wav", |path| CLIP.bwf(path, &[1; 100], ("2026-12-17", "13:25:00")));
    assert_eq!(start("a.wav", &bwf), (local(48_300), false));
    let created = written("a.wav", |path| CLIP.wav_created(path, &[1; 100], "2026-12-17"));
    assert_eq!(start("a.wav", &created), (local(0), true), "a day alone");
    let plain = written("a.wav", |path| CLIP.wav(path, &[1; 100]));
    assert_eq!(start("a.wav", &plain), (None, false));
}

#[test]
fn what_a_file_says_goes_with_its_definition() {
    for file in [TONE_WAV, LAME_MP3] {
        let found = Job::new(file.name, file.bytes).got().found;
        let recording = &found.recordings[0];
        let own = source_item(&source(&open(file.name, file.bytes))).expect("an item");
        assert_eq!(recording.about.as_ref(), Some(&own), "{}", file.name);
        let said = SoundSourceOwned::from_ww_bytes_owned(&own.value).expect("it decodes");
        assert_eq!(said.rate.get(), file.rate.get(), "{}", file.name);
        assert!(said.tags.iter().any(|tag| tag.value.as_str() == "tone"), "{}: its title", file.name);
        let [bundle] = &recording.bundles[..] else {
            panic!("{}: one bundle", file.name)
        };
        assert_eq!((&bundle.hash[..], &bundle.bytes[..]), (&SOURCE_API_HASH[..], &SOURCE_BUNDLE[..]));
    }
}

/// The FLAC file `bytes`, which has no tags, with `count` tags of 1024 bytes after its first block.
fn tagged(bytes: &[u8], count: u32) -> Vec<u8> {
    // the letters, the head of the block that is the last one so far, and its 34 bytes
    let (head, frames) = bytes.split_at(4 + 4 + 34);
    let mut head = head.to_vec();
    head[4] &= 0x7f;
    let mut tags = [&0u32.to_le_bytes()[..], &count.to_le_bytes()].concat();
    for n in 0..count {
        let tag = format!("NOTE{n:02}={n:01024}");
        tags.extend_from_slice(&(tag.len() as u32).to_le_bytes());
        tags.extend_from_slice(tag.as_bytes());
    }
    let len = (tags.len() as u32).to_be_bytes();
    [&head, &[0x84, len[1], len[2], len[3]][..], &tags, frames].concat()
}

#[test]
fn tags_that_are_too_long_together_are_left_out_and_named() {
    let bytes = tagged(&written("a.flac", |path| CLIP.flac(path, &[1; 100])), 64);
    let got = Job::new("a.flac", &bytes).got();
    let about = got.found.recordings[0].about.as_ref().expect("it says something");
    assert!(about.value.len() <= ABOUT_BYTES_MAX, "{} bytes", about.value.len());
    let said = SoundSourceOwned::from_ww_bytes_owned(&about.value).expect("it decodes");
    let kept = said.tags.iter().count();
    assert!((50..64).contains(&kept), "{kept} tags");
    let sentence = format!("{} of its tags are left out: together they are too long.", 64 - kept);
    assert_eq!(got.left_out(), [sentence]);
}

#[test]
fn a_track_stores_what_its_file_stores_on_a_clock_of_its_rate() {
    let files = [
        (TONE_WAV, Scalar::I16, Magnitude::new(1, 1, 0, -15, 0)),
        (ALAC24_M4A, Scalar::I32, Magnitude::new(1, 1, 0, -31, 0)),
        (TONE32_CAF, Scalar::F32, Magnitude::ONE),
    ];
    for (file, scalar, scale) in files {
        let found = Job::new(file.name, file.bytes).got().found;
        let recording = &found.recordings[0];
        let clock = &recording.clocks[0].clock;
        assert_eq!(clock.origin, ClockOrigin::RunStart);
        assert_eq!(clock.rate.magnitude(), Magnitude::new(file.rate.get().into(), 1, 0, 0, 0), "{}", file.name);
        let def = &recording.tracks[0].def;
        assert_eq!((&def.label[..], &def.dimensions[0].value[..]), ("Sound", file.name));
        let ItemsOwned::Numbers { element, unit: None } = &def.items else {
            panic!("{:?}", def.items)
        };
        assert_eq!(*element, ElementDesc::of(Element::of_scalar(scalar)), "{}", file.name);
        let TrackKindOwned::Series(grid) = &def.kind else {
            panic!("{:?}", def.kind)
        };
        assert_eq!(grid.scale, scale, "{}", file.name);
        assert!(grid.summaries.is_some());
    }
}

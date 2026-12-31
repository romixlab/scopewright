//! Every lane of a session read as one sound (FILE-19): files at their own rates, channels and times, and a take that
//! records.

use super::START;
use eventfull_sound::{SoundRead, SoundShape, SoundStream};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::BTreeSet;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use sw_capture::Captures;
use sw_data::import::Importer;
use sw_sound::{LaneSound, Spawn, TimelineMix, endless_patience};
use sw_sound_import_testkit::take_in;
use sw_sound_testkit::Clip;

const MS: i64 = 1_000_000;

/// A file of the session: its name, its rate and channels, the value of each channel, its start and length.
struct File<'a> {
    name: &'a str,
    rate: u32,
    values: &'a [i64],
    start_ms: i64,
    ms: u32,
}

/// The lanes of a session that holds `files`, each on a track of its own.
fn lanes(dir: &Path, files: &[File<'_>]) -> Vec<LaneSound> {
    let captures = Captures::in_memory(sw_session_clock::SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
    for (run, file) in (1..).zip(files) {
        let path = dir.join(file.name);
        let frames = usize::try_from(file.rate / 1_000 * file.ms).expect("a short clip");
        let channels = u16::try_from(file.values.len()).expect("few channels");
        let clip = Clip { rate: file.rate, bytes: 2 };
        clip.wav_channels(&path, channels, &file.values.repeat(frames)).expect("the clip written");
        let at = Tick(START.0 + file.start_ms * MS);
        take_in(&Importer::in_place(), &captures, run, &path, (file.name, at)).expect("the clip taken in");
    }
    LaneSound::all(&captures).expect("a read")
}

fn threads() -> Spawn {
    Arc::new(|name: &str, work: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name(name.to_owned()).spawn(work).map(drop))
}

fn mix(lanes: Vec<LaneSound>) -> TimelineMix {
    TimelineMix::new(lanes, threads(), endless_patience()).expect("lanes")
}

fn stereo() -> SoundShape {
    SoundShape {
        rate: NonZeroU32::new(48_000).expect("not 0"),
        channels: NonZeroU16::new(2).expect("not 0"),
    }
}

/// `sound` at 48 kHz, two channels, from one millisecond after [START] to another.
fn read<S: SoundRead<Error = sw_sound::SoundError>>(sound: &mut S, [from, to]: [i64; 2]) -> Vec<f32> {
    let span = TickSpan::new(Tick(START.0 + from * MS), Tick(START.0 + to * MS)).expect("ordered");
    let mut stream = sound.sound(span, stereo()).expect("a stream");
    let (mut out, mut room) = (Vec::new(), vec![0.0; 3_000]);
    loop {
        let values = stream.read(&mut room).expect("a read");
        if values == 0 {
            return out;
        }
        out.extend_from_slice(&room[..values]);
    }
}

/// The left and the right value at `ms` of what [read] gave from 0 on.
fn at(sound: &[f32], ms: usize) -> [f32; 2] {
    [sound[ms * 96], sound[ms * 96 + 1]]
}

#[track_caller]
fn assert_near(heard: [f32; 2], expected: [f32; 2], what: &str) {
    let is_near = heard.iter().zip(&expected).all(|(a, b)| (a - b).abs() < 2e-3);
    assert!(is_near, "{what}: {heard:?} for {expected:?}");
}

#[test]
fn files_of_any_rate_and_channels_play_together_at_their_times() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    // a quarter on both sides; an eighth left and a half right; a quarter negated
    let lanes = lanes(
        dir.path(),
        &[
            File {
                name: "one.wav",
                rate: 48_000,
                values: &[8_192],
                start_ms: 0,
                ms: 200,
            },
            File {
                name: "two.wav",
                rate: 44_100,
                values: &[4_096, 16_384],
                start_ms: 100,
                ms: 200,
            },
            File {
                name: "three.wav",
                rate: 192_000,
                values: &[-8_192],
                start_ms: 400,
                ms: 100,
            },
        ],
    );
    let heard = read(&mut mix(lanes).sound(), [0, 600]);
    assert_eq!(heard.len(), 600 * 96, "every sample of the span");
    assert_eq!(at(&heard, 50), [0.25, 0.25], "a single track plays on every side");
    assert_near(at(&heard, 150), [0.375, 0.75], "two together, none quieter");
    assert_near(at(&heard, 250), [0.125, 0.5], "the second alone, each channel at its side");
    assert_eq!(at(&heard, 350), [0.0, 0.0], "silence between them");
    assert_near(at(&heard, 450), [-0.25, -0.25], "the third");
    assert_eq!(at(&heard, 550), [0.0, 0.0], "silence after the last");
}

#[test]
fn a_track_alone_sounds_bit_for_bit_as_its_lane() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let files = [File {
        name: "one.wav",
        rate: 44_100,
        values: &[30_000, -20_000],
        start_ms: 0,
        ms: 300,
    }];
    let lanes = lanes(dir.path(), &files);
    let [lane] = lanes.as_slice() else { panic!("one lane") };
    // over the middle: at a jump from silence the resampler itself rings past full scale
    let alone = read(&mut lane.clone(), [100, 290]);
    let mixed = read(&mut mix(lanes).sound(), [100, 200]);
    assert_eq!(mixed.len(), 100 * 96);
    assert!(alone.iter().zip(&mixed).all(|(a, b)| a.to_bits() == b.to_bits()), "not a bit differs");
}

#[test]
fn a_track_left_out_is_silent_and_sounds_again() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let lanes = lanes(
        dir.path(),
        &[
            File {
                name: "one.wav",
                rate: 48_000,
                values: &[8_192],
                start_ms: 0,
                ms: 100,
            },
            File {
                name: "two.wav",
                rate: 48_000,
                values: &[16_384],
                start_ms: 0,
                ms: 100,
            },
        ],
    );
    let (one, two) = (lanes[0].track(), lanes[1].track());
    let mut mix = mix(lanes);
    let middle = Tick(START.0 + 50 * MS);
    assert_eq!(at(&read(&mut mix.sound(), [0, 100]), 50), [0.75; 2]);
    assert_eq!(mix.sounding(middle), BTreeSet::from([one, two]));

    assert!(mix.leave_out(&BTreeSet::from([two])), "it changes what is heard");
    assert!(!mix.leave_out(&BTreeSet::from([two])), "the same again changes nothing");
    assert_eq!(at(&read(&mut mix.sound(), [0, 100]), 50), [0.25; 2]);
    assert_eq!(mix.sounding(middle), BTreeSet::from([one]));
    assert_eq!(mix.sounding(Tick(START.0 + 100 * MS)), BTreeSet::new(), "nothing stands past their end");

    mix.leave_out(&BTreeSet::new());
    assert_eq!(at(&read(&mut mix.sound(), [0, 100]), 50), [0.75; 2]);
}

#[test]
fn the_same_lanes_again_change_nothing_and_one_less_does() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut lanes = lanes(
        dir.path(),
        &[
            File {
                name: "one.wav",
                rate: 48_000,
                values: &[8_192],
                start_ms: 0,
                ms: 100,
            },
            File {
                name: "two.wav",
                rate: 48_000,
                values: &[16_384],
                start_ms: 0,
                ms: 300,
            },
        ],
    );
    // they come in the order of their tracks' ids, which says nothing of the files
    lanes.sort_by_key(|lane| lane.info().length.map(|length| length.0));
    let mut mix = mix(lanes.clone());
    assert!(!mix.renew(lanes.clone()), "the same runs");
    let end = |mix: &TimelineMix| mix.reach().map(|reach| reach.now().span.end());
    assert_eq!(end(&mix), Some(Tick(START.0 + 300 * MS)), "up to the end of the last");
    lanes.remove(1);
    assert!(mix.renew(lanes), "one is gone");
    assert_eq!(end(&mix), Some(Tick(START.0 + 100 * MS)));
    assert_eq!(at(&read(&mut mix.sound(), [0, 100]), 50), [0.25; 2]);
}

/// A file never waits for a play far from it; only takes that record are left out of one (see `take`).
#[test]
fn a_play_hears_every_file_wherever_it_starts() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let lanes = lanes(
        dir.path(),
        &[
            File {
                name: "one.wav",
                rate: 48_000,
                values: &[8_192],
                start_ms: 0,
                ms: 100,
            },
            File {
                name: "two.wav",
                rate: 48_000,
                values: &[16_384],
                start_ms: 500,
                ms: 100,
            },
        ],
    );
    for ms in [-100, 50, 300, 900] {
        let heard = TimelineMix::heard_from(lanes.clone(), Tick(START.0 + ms * MS), Ticks(1_000 * MS));
        assert_eq!(heard.len(), 2, "from {ms} ms");
    }
}

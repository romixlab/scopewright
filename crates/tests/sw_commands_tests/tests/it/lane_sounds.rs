//! The lanes of a project as the sound of a film (PLAT-82), one alone or all together (FILE-19): what a sound file's lane holds at its samples, silence where
//! it holds none, and the lane a sound card records onto now (PLAT-83).

use crate::Bench;
use crate::record::record;
use crate::session::name;
use crate::sound::path;
use crate::sound_card::{card, of_card};
use core::f32::consts::TAU;
use eventfull_audio_in::{FakeEndpoint, UMC202HD_ID};
use std::collections::BTreeSet;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_capture_api::Capture as _;
use sw_devices::SOUND_KEY_PREFIX;
use sw_picture_api::video::{ClipSpan, Speed};
use sw_session_api::{FileOpened, JobStateOwned, Jobs as _, OntoStart, OpenedFile, Session as _, Spill, Tapes as _};
use sw_sound::LaneSound;
use sw_sound_testkit::Clip;
use sw_video::{Heard, LaneSounds, SoundLost, Sounds, heard};
use ww_si::{Count, Nanos};

const SECOND: i64 = 1_000_000_000;
/// Where the first file starts.
const START: i64 = 2 * SECOND;
/// The samples of a film's second.
const RATE: usize = 48_000;
/// A 24-bit sample's full scale.
const FULL: f32 = 8_388_608.0;

/// A mono 24-bit WAV file of `samples` at 48 kHz whose sample `k` is `first + k`.
fn counted(file: &Path, first: i64, samples: i64) {
    let values: Vec<i64> = (first..first + samples).collect();
    Clip { rate: 48_000, bytes: 3 }.wav(file, &values).expect("the clip written");
}

/// Waits until the file is read, however long it is; its run.
async fn read(bench: &Bench, opened: OpenedFile) -> RunId {
    let session = bench.served.session();
    loop {
        let info = session.jobs().one(&Bench::person(), opened.job).await.expect("the job is listed");
        if info.state != JobStateOwned::Running {
            assert_eq!(info.state, JobStateOwned::Done, "the file is read");
            return opened.run;
        }
        tokio::task::yield_now().await;
    }
}

/// Opens the sound `file` at [START]: its run and its track.
async fn open(bench: &Bench, file: &Path) -> TrackRef {
    let (file, start) = (file.to_str().expect("text"), SessionTime::new(Nanos::new(START)));
    let session = bench.served.session();
    let opened = session.tapes().open_sound(&Bench::person(), path(file), Some(start), false).await;
    let run = read(bench, opened.expect("opened")).await;
    let captures = bench.commands.captures();
    let (track, _) = sw_sound::sound_track(captures.store(), run).expect("readable").expect("a sound track");
    TrackRef { run, track }
}

/// The left channel of `samples` samples of `lane` from `from` on; the right one is checked to be the same.
fn left(lanes: &mut dyn LaneSounds, lane: TrackId, from: i64, samples: u32) -> Vec<f32> {
    let sound = lanes
        .samples(lane, SessionTime::new(Nanos::new(from)), Count::new(samples))
        .expect("the lane reads");
    assert_eq!(sound.len(), samples as usize * 2, "every sample asked for");
    let sides = sound.chunks_exact(2).map(|sides| {
        assert_eq!(sides[0], sides[1], "one channel sounds on both sides");
        sides[0]
    });
    sides.collect()
}

/// The values of a [counted] file from its value `first` on.
fn values(first: usize, samples: usize) -> Vec<f32> {
    (first..first + samples).map(|value| value as f32 / FULL).collect()
}

#[tokio::test(start_paused = true)]
async fn a_lane_reads_on_jumps_and_is_silent_where_it_holds_nothing() {
    let bench = Bench::new();
    let file = bench.root.path().join("first.wav");
    counted(&file, 1, 48_000);
    let lane = open(&bench, &file).await;
    let mut lanes = bench.commands.lane_sounds();

    let before = left(&mut *lanes, lane.track, START - SECOND / 100, 960);
    assert_eq!(before[..480], [0.0; 480], "before the lane");
    assert_eq!(before[480..], values(1, 480), "its first samples");
    // 1 000 samples take no whole nanoseconds
    for at in 0..10_i64 {
        let from = START + SECOND / 100 + at * 1_000 * SECOND / 48_000;
        assert_eq!(
            left(&mut *lanes, lane.track, from, 1_000),
            values(481 + at as usize * 1_000, 1_000),
            "read on, part {at}"
        );
    }
    assert_eq!(left(&mut *lanes, lane.track, START, 480), values(1, 480), "a jump back");
    let end = left(&mut *lanes, lane.track, START + SECOND - SECOND / 100, 960);
    assert_eq!(end[..480], values(47_521, 480), "its last samples");
    assert_eq!(end[480..], [0.0; 480], "after the lane");
}

/// A gap between two files on a lane is silence, and a file placed onto the lane after it was opened is heard.
#[tokio::test(start_paused = true)]
async fn a_gap_is_silent_and_a_lane_that_grew_is_read_further() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    counted(&first, 1, 4_800);
    counted(&second, 100_001, 4_800);
    let lane = open(&bench, &first).await;
    let mut lanes = bench.commands.lane_sounds();
    assert_eq!(left(&mut *lanes, lane.track, START + SECOND, 480), [0.0; 480], "nothing there yet");

    let at = OntoStart::At(SessionTime::new(Nanos::new(START + SECOND)));
    let file = path(second.to_str().expect("text"));
    let session = bench.served.session();
    let placed = session.tapes().open_file_onto(&Bench::person(), file, lane, at, Spill::Ask).await;
    let FileOpened::Sound(opened) = placed.expect("placed") else {
        panic!("a sound, read at once")
    };
    read(&bench, opened).await;

    let sound = left(&mut *lanes, lane.track, START, 52_800);
    assert_eq!(sound[..4_800], values(1, 4_800), "the first file");
    assert!(sound[4_800..RATE].iter().all(|value| *value == 0.0), "the gap");
    assert_eq!(sound[RATE..], values(100_001, 4_800), "the second file");
}

#[tokio::test(start_paused = true)]
async fn a_lane_of_no_open_project_is_unread() {
    let bench = Bench::new();
    let mut lanes = bench.commands.lane_sounds();
    let gone = lanes.samples(TrackId(0xdead), SessionTime::new(Nanos::new(0)), Count::new(480));
    assert!(matches!(gone, Err(SoundLost::Unread(_))), "{gone:?}");
}

/// FILE-19: a film hears all tracks together as the timeline plays them, one that comes later too, but those left out.
#[tokio::test(start_paused = true)]
async fn all_lanes_are_heard_together_but_those_left_out() {
    let bench = Bench::new();
    let (first, second) = (bench.root.path().join("first.wav"), bench.root.path().join("second.wav"));
    counted(&first, 1, 9_600);
    counted(&second, 100_001, 4_800);
    let mut lanes = bench.commands.lane_sounds();
    let mut mixed = |left_out: &[TrackId], from: i64, samples: u32| {
        let left_out: BTreeSet<TrackId> = left_out.iter().copied().collect();
        let sound = lanes
            .mixed(&left_out, SessionTime::new(Nanos::new(from)), Count::new(samples))
            .expect("the project reads");
        assert_eq!(sound.len(), samples as usize * 2, "every sample asked for");
        sound.chunks_exact(2).map(|sides| sides[0]).collect::<Vec<f32>>()
    };
    assert_eq!(mixed(&[], START, 480), [0.0; 480], "a project without sound");
    let one = open(&bench, &first).await.track;
    assert_eq!(mixed(&[], START, 480), values(1, 480), "one track sounds as it is");

    let two = open(&bench, &second).await.track;
    let sum: Vec<f32> = values(481, 480).iter().zip(values(100_481, 480)).map(|(a, b)| a + b).collect();
    let on = START + SECOND / 100;
    assert_eq!(mixed(&[], on, 480), sum, "the second joins where it stands, and neither is quieter for it");
    assert_eq!(mixed(&[two], on, 480), values(481, 480), "without the second");
    assert_eq!(mixed(&[one], on, 480), values(100_481, 480), "without the first");
    assert_eq!(mixed(&[one, two], on, 480), [0.0; 480]);
    assert_eq!(mixed(&[], START + SECOND / 10, 480), values(4_801, 480), "the second has ended");
}

/// Five minutes at 44.1 kHz heard a second at a time: a tone of 100 Hz, of which a step at its zeros is 0.0065 a sample.
#[tokio::test(start_paused = true)]
async fn a_lane_at_another_rate_does_not_drift() {
    const MINUTES: usize = 5;
    /// The samples of a period of the tone in the file and in the film.
    const PERIOD: [usize; 2] = [441, 480];
    let bench = Bench::new();
    let file = bench.root.path().join("tone.wav");
    let tone = |at: usize, period: usize| 0.5 * (TAU * at as f32 / period as f32).sin();
    let period: Vec<i64> = (0..PERIOD[0]).map(|at| (tone(at, PERIOD[0]) * 32_768.0).round() as i64).collect();
    let tones = period.iter().copied().cycle().take(44_100 * 60 * MINUTES);
    Clip { rate: 44_100, bytes: 2 }.wav(&file, &tones.collect::<Vec<_>>()).expect("the clip written");
    let lane = open(&bench, &file).await;
    let mut lanes = bench.commands.lane_sounds();

    let note = Heard {
        from: ClipSpan::new(0),
        playhead: SessionTime::new(Nanos::new(START)),
        speed: Speed::RECORDED,
        sounds: Sounds::Lane(lane.track),
    };
    for second in 0..60 * MINUTES as u64 {
        let span = [second, second + 1].map(|at| ClipSpan::new(at * SECOND.unsigned_abs()));
        let sound = heard(std::slice::from_ref(&note), span, &mut *lanes).expect("the lane reads");
        assert_eq!(sound.len(), RATE * 2, "second {second}");
        // the file begins and ends at once, which a resampler rounds off
        if second == 0 || second + 1 == 60 * MINUTES as u64 {
            continue;
        }
        let off = sound
            .chunks_exact(2)
            .enumerate()
            .map(|(at, sides)| (sides[0] - tone(at % PERIOD[1], PERIOD[1])).abs());
        let most = off.fold(0.0, f32::max);
        assert!(most < 0.003, "less than half a sample off in second {second}: {most}");
    }
}

#[tokio::test]
async fn a_sound_card_that_records_has_its_lane() {
    let bench = Bench::new();
    let key = format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}");
    card(&bench, FakeEndpoint::umc202hd()).await;
    assert_eq!(bench.commands.take_of_card(&key), None, "it does not record");
    let captures = bench.commands.captures();

    record(&bench, of_card()).await.expect("records");
    let lane = loop {
        if let Some(lane) = bench.commands.take_of_card(&key) {
            break lane;
        }
        tokio::task::yield_now().await;
    };
    let start = loop {
        let span = LaneSound::open(&captures, lane).expect("readable").map(|sound| sound.span());
        if let Some(span) = span.filter(|span| span.end().0 - span.start().0 >= SECOND / 50) {
            break span.start().0;
        }
        tokio::task::yield_now().await;
    };
    assert_eq!(bench.commands.take_of_card(&format!("{SOUND_KEY_PREFIX}another")), None, "another card");
    assert_eq!(bench.commands.take_of_card(UMC202HD_ID), None, "no key of a sound card");

    // another project in front does not take the lane away
    let other = bench.served.session().new(&Bench::person(), name("bench B")).await.expect("room for one more");
    assert_eq!(bench.commands.focused(), other);
    assert_eq!(bench.commands.take_of_card(&key), Some(lane));
    let mut lanes = bench.commands.lane_sounds();
    let mut sound = |from: i64| lanes.samples(lane, SessionTime::new(Nanos::new(from)), Count::new(480)).expect("the lane reads");
    let recorded = sound(start);
    assert!(recorded.iter().any(|value| *value != 0.0), "what it recorded");
    assert_eq!(sound(start + 3_600 * SECOND * 24), [0.0; 960], "what it has not recorded yet");
    assert_eq!(sound(start), recorded, "the same after a jump");

    let first = bench.served.session().list(&Bench::person()).await.expect("readable");
    let first = first.iter().map(|info| info.id).find(|id| *id != other).expect("the project that records");
    bench.served.session().attach(&Bench::person(), first).await.expect("an open session");
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    assert_eq!(bench.commands.take_of_card(&key), None, "its take ended");
}

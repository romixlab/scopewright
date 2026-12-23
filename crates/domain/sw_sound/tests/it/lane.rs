//! Two files' runs on one track read as one lane: each where it stands, silence between them (FILE-7).

use super::{START, wav};
use eventfull_sound::{SoundRead, SoundStream};
use eventfull_time::{Tick, TickSpan};
use sw_capture::Captures;
use sw_sound::{LaneSound, SoundFile, write};

/// Samples in each clip: a hundredth of a second.
const SAMPLES: usize = 1_920;
/// A clip's length, and the gap between the two.
const LEN_NS: i64 = 10_000_000;
/// Where the second clip starts: a gap of [LEN_NS] after the first.
const SECOND: Tick = Tick(START.0 + 2 * LEN_NS);

/// A store holding a clip of `first` at [START] and one of `second` at [SECOND], each a run of its own on one track.
fn two_runs(dir: &std::path::Path, (first, second): (i64, i64)) -> Captures {
    two_runs_at(dir, (first, second), SECOND)
}

/// A store holding a clip of `first` at [START] and, begun later, one of `second` at `at`, on one track.
fn two_runs_at(dir: &std::path::Path, (first, second): (i64, i64), at: Tick) -> Captures {
    let captures = Captures::in_memory(sw_capture::SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
    let mut tracks = Vec::new();
    for (run, name, value, at) in [(1, "first.wav", first, START), (2, "second.wav", second, at)] {
        let mut capture = captures.begin(run).expect("a run");
        let mut file = SoundFile::open_path(&wav(dir, name, 2, &[value; SAMPLES])).expect("the clip opens");
        tracks.push(write(&mut capture, &mut file, "lane.wav", at).expect("the clip written").track);
        capture.close().expect("the run closed");
    }
    assert_eq!(tracks.first(), tracks.last(), "both clips lie on one track");
    captures
}

/// Every sample of `lane` over `span` at the clips' own shape.
fn read(lane: &mut LaneSound, span: TickSpan) -> Vec<f32> {
    let shape = lane.info().shape();
    let mut stream = lane.sound(span, shape).expect("a stream");
    let mut out = Vec::new();
    let mut buf = vec![0.0; 700];
    loop {
        let n = stream.read(&mut buf).expect("a read");
        if n == 0 {
            return out;
        }
        out.extend_from_slice(buf.get(..n).expect("n fits"));
    }
}

#[test]
fn a_lane_reads_the_first_clip_silence_over_the_gap_then_the_second() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_runs(dir.path(), (8_192, 16_384));
    let gap = Tick(START.0 + LEN_NS + LEN_NS / 2);
    let mut lane = LaneSound::at(&captures, gap).expect("a read").expect("the gap lies on the lane");
    assert_eq!(
        lane.span(),
        TickSpan::new(START, Tick(SECOND.0 + LEN_NS)).expect("ordered"),
        "both clips and the gap"
    );
    let span = lane.span();
    let samples = read(&mut lane, span);
    assert_eq!(samples.len(), 3 * SAMPLES, "two clips and a gap as long");
    let (first, rest) = samples.split_at(SAMPLES);
    let (gap, second) = rest.split_at(SAMPLES);
    assert!(first.iter().all(|v| *v == 0.25), "the first clip");
    assert!(gap.iter().all(|v| *v == 0.0), "silence over the gap");
    assert!(second.iter().all(|v| *v == 0.5), "the second clip");
}

#[test]
fn a_lane_read_from_the_gap_starts_with_silence() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_runs(dir.path(), (8_192, 16_384));
    let track = LaneSound::at(&captures, START).expect("a read").expect("the lane").track();
    let mut lane = LaneSound::open(&captures, track).expect("a read").expect("the lane");
    let from = Tick(START.0 + LEN_NS + LEN_NS / 2);
    let span = TickSpan::new(from, lane.span().end()).expect("ordered");
    let samples = read(&mut lane, span);
    assert_eq!(samples.len(), SAMPLES / 2 + SAMPLES, "half the gap, then the second clip");
    let (gap, second) = samples.split_at(SAMPLES / 2);
    assert!(gap.iter().all(|v| *v == 0.0), "silence up to the second clip");
    assert!(second.iter().all(|v| *v == 0.5), "the second clip");
    assert!(LaneSound::at(&captures, Tick(START.0 - 1)).expect("a read").is_none(), "no lane before the first");
}

/// Play from where no lane stands looks for the next one ahead (TL-286).
#[test]
fn the_lane_after_a_time_is_the_next_that_starts() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_runs(dir.path(), (8_192, 16_384));
    let after = |at| LaneSound::after(&captures, at).expect("a read").map(|lane| lane.span().start());
    assert_eq!(after(Tick(START.0 - 1)), Some(START), "the lane ahead");
    assert_eq!(after(START), None, "a lane that starts at the time is not ahead, and its second clip is no lane");
}

/// Playing backward from where no lane stands looks for the last one behind (FILE-7).
#[test]
fn the_lane_before_a_time_is_the_last_that_ended() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_runs(dir.path(), (8_192, 16_384));
    let end = LaneSound::at(&captures, START).expect("a read").expect("the lane").span().end();
    let before = |at| LaneSound::before(&captures, at).expect("a read").map(|lane| lane.span().end());
    assert_eq!(before(end), Some(end), "a lane that ends at the time is behind");
    assert_eq!(before(Tick(end.0 - 1)), None, "one that still sounds is not");
}

#[test]
fn where_two_clips_overlap_the_one_on_top_plays() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_runs_at(dir.path(), (8_192, 16_384), Tick(START.0 + LEN_NS / 2));
    let mut lane = LaneSound::at(&captures, START).expect("a read").expect("the lane");
    let span = lane.span();
    assert_eq!(span, TickSpan::new(START, Tick(START.0 + LEN_NS * 3 / 2)).expect("ordered"), "both clips");
    let samples = read(&mut lane, span);
    assert_eq!(samples.len(), SAMPLES * 3 / 2, "half the first clip, then the whole second");
    let (first, second) = samples.split_at(SAMPLES / 2);
    assert!(first.iter().all(|v| *v == 0.25), "the first clip up to the second");
    assert!(second.iter().all(|v| *v == 0.5), "the second clip, drawn over the first, from its start");
}

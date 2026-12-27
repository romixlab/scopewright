//! The sound of a film: each stretch of a lane at its sample, silence elsewhere.

use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{SessionTime, TrackId};
use sw_picture_api::video::{ClipSpan, Speed};
use sw_video::{Heard, LaneSounds, SoundLost, Sounds, heard};
use ww_si::units::Sample;
use ww_si::{Count, Nanos};

const LANE: TrackId = TrackId(7);
/// A lane that sounds with it.
const OTHER: TrackId = TrackId(9);
/// A lane that cannot be read.
const GONE: TrackId = TrackId(8);
const MS: u64 = 1_000_000;
const SECOND: u64 = 1_000 * MS;
/// The samples of a fade.
const FADE: usize = 96;

/// A lane whose sample is its own index, the right channel the left negated: it holds `samples` of them from session
/// time 0 on, silence in `gap`.
struct Indexed {
    samples: i64,
    gap: core::ops::Range<i64>,
    /// How often it was asked.
    asked: usize,
}

impl Indexed {
    fn new(samples: i64) -> Self {
        Self { samples, gap: 0..0, asked: 0 }
    }
}

impl LaneSounds for Indexed {
    fn samples(&mut self, lane: TrackId, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost> {
        self.asked += 1;
        if lane != LANE {
            return Err(SoundLost::Unread("no such lane".to_owned()));
        }
        // the nearest sample: a session time is a whole nanosecond
        let first = (from.raw() * 6 + 62_500).div_euclid(125_000);
        let given = (first..self.samples).take(count.get() as usize);
        let value = |at: i64| if at < 0 || self.gap.contains(&at) { 0.0 } else { at as f32 };
        Ok(given.flat_map(|at| [value(at), -value(at)]).collect())
    }

    /// The lane and a second one as loud, unless they are left out.
    fn mixed(&mut self, left_out: &BTreeSet<TrackId>, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost> {
        let heard = [LANE, OTHER].iter().filter(|lane| !left_out.contains(lane)).count();
        let lane = self.samples(LANE, from, count)?;
        Ok(lane.into_iter().map(|value| value * heard as f32).collect())
    }
}

fn note(from: u64, playhead: u64, lane: Option<TrackId>) -> Heard {
    Heard {
        from: ClipSpan::new(from),
        playhead: SessionTime::new(Nanos::new(i64::try_from(playhead).expect("a short film"))),
        speed: Speed::RECORDED,
        sounds: lane.map_or(Sounds::Nothing, Sounds::Lane),
    }
}

/// The left channel of the film from `from` to `to`; the right one is checked to be the left negated.
fn left(notes: &[Heard], [from, to]: [u64; 2], lane: &mut Indexed) -> Vec<f32> {
    let sound = heard(notes, [ClipSpan::new(from), ClipSpan::new(to)], lane).expect("the lane reads");
    let sides = sound.chunks_exact(2).map(|sides| {
        assert_eq!(sides[1], -sides[0], "left and right by turns");
        sides[0]
    });
    sides.collect()
}

/// That `film` over `samples` is the lane from its sample `from` on, the fades at both ends left out.
fn assert_plays(film: &[f32], samples: core::ops::Range<usize>, from: usize) {
    let begins = samples.start;
    for at in begins + FADE..samples.end - FADE {
        assert_eq!(film[at], (from + at - begins) as f32, "sample {at} of the film");
    }
}

fn assert_silent(film: &[f32], samples: core::ops::Range<usize>) {
    assert!(film[samples.clone()].iter().all(|value| *value == 0.0), "silence over {samples:?}");
}

#[test]
fn a_play_a_pause_and_a_jump_are_at_their_samples() {
    // plays from 2 s, pauses at 3 s, plays again from 10 s after a jump, jumps back to 1 s while it plays
    let notes = [
        note(SECOND, 2 * SECOND, Some(LANE)),
        note(2 * SECOND, 3 * SECOND, None),
        note(2 * SECOND + 500 * MS, 10 * SECOND, Some(LANE)),
        note(3 * SECOND, SECOND, Some(LANE)),
    ];
    let film = left(&notes, [0, 4 * SECOND], &mut Indexed::new(48_000 * 20));
    assert_eq!(film.len(), 4 * 48_000);
    assert_silent(&film, 0..48_000);
    assert_plays(&film, 48_000..96_000, 96_000);
    assert_silent(&film, 96_000..120_000);
    assert_plays(&film, 120_000..144_000, 480_000);
    assert_plays(&film, 144_000..192_000 + FADE, 48_000);
}

#[test]
fn a_gap_and_the_end_of_a_lane_move_nothing_up() {
    let mut lane = Indexed { gap: 10_000..20_000, ..Indexed::new(40_000) };
    let film = left(&[note(0, 0, Some(LANE))], [0, SECOND], &mut lane);
    assert_eq!(film.len(), 48_000, "what the lane does not hold is silence");
    assert_plays(&film, 0..10_000 + FADE, 0);
    assert_silent(&film, 10_000..20_000);
    assert_eq!(film[20_000], 20_000.0);
    assert_eq!(film[39_999], 39_999.0);
    assert_silent(&film, 40_000..48_000);
}

#[test]
fn a_stretch_fades_inside_itself() {
    let notes = [note(100 * MS, 10 * SECOND, Some(LANE)), note(200 * MS, 0, None)];
    let film = left(&notes, [0, 300 * MS], &mut Indexed::new(48_000 * 20));
    assert_silent(&film, 0..4_801);
    assert_eq!(film[4_800 + FADE / 2], (480_000 + FADE / 2) as f32 / 2.0, "half as loud after 1 ms");
    assert_eq!(film[4_800 + FADE], (480_000 + FADE) as f32);
    assert_eq!(film[9_599 - FADE], (480_000 + 4_799 - FADE) as f32);
    assert_eq!(film[9_599 - FADE / 2], (480_000 + 4_799 - FADE / 2) as f32 / 2.0);
    assert_silent(&film, 9_599..14_400);
}

#[test]
fn calls_one_after_another_equal_one_call() {
    // moments between two samples, and a stretch over several calls
    let notes = [
        note(333_333_333, SECOND, Some(LANE)),
        note(100 * SECOND + 1, 5 * SECOND, Some(LANE)),
        note(200 * SECOND + 7, 0, None),
        note(201 * SECOND + 10_000, 60 * SECOND, Some(LANE)),
    ];
    let mut lane = Indexed::new(48_000 * 300);
    let whole = left(&notes, [0, 300 * SECOND], &mut lane);
    let seconds: Vec<f32> = (0..300).flat_map(|at| left(&notes, [at * SECOND, (at + 1) * SECOND], &mut lane)).collect();
    assert_eq!(whole.len(), 300 * 48_000);
    assert!(whole == seconds, "neither a sample twice nor a missing one");
    // moments that are no whole samples
    let step = 33_333_333;
    let frames: Vec<f32> = (0..90).flat_map(|at| left(&notes, [at * step, (at + 1) * step], &mut lane)).collect();
    assert!(whole.starts_with(&frames), "frame by frame");
}

#[test]
fn a_note_before_the_first_moment_still_counts() {
    let film = left(&[note(SECOND, 0, Some(LANE))], [60 * SECOND, 61 * SECOND], &mut Indexed::new(48_000 * 100));
    assert_eq!(film[0], (59 * 48_000) as f32);
    assert_eq!(film[47_999], (60 * 48_000 - 1) as f32);
}

#[test]
fn muted_and_another_speed_are_silence() {
    let fast = Heard { speed: Speed { times: 2, over: 1 }, ..note(0, 0, Some(LANE)) };
    let mut lane = Indexed::new(48_000);
    for notes in [vec![], vec![note(0, 0, None)], vec![fast]] {
        let film = left(&notes, [0, SECOND], &mut lane);
        assert_eq!(film.len(), 48_000);
        assert_silent(&film, 0..48_000);
    }
    assert_eq!(lane.asked, 0, "no lane is read for silence");
}

#[test]
fn a_lane_that_is_gone_says_so_and_an_empty_span_holds_nothing() {
    let mut lane = Indexed::new(48_000);
    let gone = heard(&[note(0, 0, Some(GONE))], [ClipSpan::new(0), ClipSpan::new(SECOND)], &mut lane);
    assert_eq!(gone, Err(SoundLost::Unread("no such lane".to_owned())));
    assert!(left(&[note(0, 0, Some(LANE))], [SECOND, SECOND], &mut lane).is_empty());
    assert!(left(&[note(0, 0, Some(LANE))], [SECOND, 0], &mut lane).is_empty(), "an end before its start");
}

#[test]
fn all_tracks_are_heard_together_but_those_left_out() {
    let all = |left_out: &[TrackId]| Heard {
        sounds: Sounds::AllBut(Arc::new(left_out.iter().copied().collect())),
        ..note(0, 0, None)
    };
    let mut lane = Indexed::new(48_000);
    let mut third = |left_out: &[TrackId]| left(&[all(left_out)], [0, SECOND], &mut lane)[1_000];
    assert_eq!(third(&[]), 2_000.0, "both");
    assert_eq!(third(&[OTHER]), 1_000.0, "one is left out");
    assert_eq!(third(&[LANE, OTHER]), 0.0, "none is left");
}

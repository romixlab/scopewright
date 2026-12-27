//! A mix over lanes made up here: at 1 kHz a sample is a millisecond, so every sum is worked out by hand.

use super::*;
use crate::reach::Reached;
use crate::shelf::{Pour, Wait, endless_patience};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Condvar;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::time::{Duration, Instant};

const MS: i64 = 1_000_000;
/// Against a hang only.
const WAIT: Duration = Duration::from_secs(60);

/// A door a lane's reader waits at.
#[derive(Default)]
struct Door {
    is_open: Mutex<bool>,
    opened: Condvar,
}

impl Door {
    fn open(&self) {
        *held(&self.is_open) = true;
        self.opened.notify_all();
    }

    fn pass(&self) {
        let is_open = held(&self.is_open);
        let passed = self.opened.wait_timeout_while(is_open, WAIT, |is_open| !*is_open);
        assert!(!passed.expect("no panic at the door").1.timed_out(), "the door opened");
    }
}

/// A lane that holds `value` from its start to its end.
struct Fake {
    track: u64,
    start: i64,
    end: AtomicI64,
    grows: AtomicBool,
    value: f32,
    is_heard: AtomicBool,
    door: Option<Arc<Door>>,
    fails: bool,
}

impl Fake {
    /// The lane `track` with `value` between two milliseconds.
    fn new(track: u64, value: f32, [start, end]: [i64; 2]) -> Self {
        Self {
            track,
            start,
            end: AtomicI64::new(end),
            grows: AtomicBool::new(false),
            value,
            is_heard: AtomicBool::new(true),
            door: None,
            fails: false,
        }
    }
}

impl Lane for Fake {
    fn tracks(&self) -> Vec<TrackId> {
        vec![TrackId(self.track)]
    }

    fn reached(&self) -> Reached {
        let end = self.end.load(Ordering::Acquire);
        Reached {
            span: TickSpan::new(Tick(self.start * MS), Tick(end * MS)).expect("ordered"),
            grows: self.grows.load(Ordering::Acquire),
        }
    }

    fn is_heard(&self) -> bool {
        self.is_heard.load(Ordering::Acquire)
    }

    fn begin(&self, span: TickSpan, shape: SoundShape) -> Result<Pour, SoundError> {
        if self.fails {
            return Err(SoundError::Shape);
        }
        let (rate, channels) = (i64::from(shape.rate.get()), usize::from(shape.channels.get()));
        let (start, value, door) = (self.start * MS, self.value, self.door.clone());
        let from = span.start().0;
        let mut next = 0;
        Ok(Box::new(move |out: &mut [f32]| {
            if let Some(door) = &door {
                door.pass();
            }
            for sample in out.chunks_exact_mut(channels) {
                let at = from + next * 1_000_000_000 / rate;
                sample.fill(if at >= start { value } else { 0.0 });
                next += 1;
            }
            Ok(out.len())
        }))
    }
}

fn threads() -> Spawn {
    Arc::new(|name: &str, work: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name(name.to_owned()).spawn(work).map(drop))
}

fn shape(rate: u32, channels: u16) -> SoundShape {
    SoundShape {
        rate: NonZeroU32::new(rate).expect("not 0"),
        channels: NonZeroU16::new(channels).expect("not 0"),
    }
}

fn mixed(lanes: impl IntoIterator<Item = Arc<Fake>>, patience: Patience, spawn: Spawn) -> TimelineSound {
    let lanes = (1..).zip(lanes).map(|(number, lane)| -> Numbered { (number, lane) });
    TimelineSound {
        shared: Arc::new(Shared::new(lanes.collect(), spawn, patience)),
        info: AudioInfo { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN, length: None },
    }
}

/// `lanes` together, each waited for.
fn together(lanes: Vec<Fake>) -> TimelineSound {
    mixed(lanes.into_iter().map(Arc::new), endless_patience(), threads())
}

/// The mix from one millisecond to another at 1 kHz, one channel.
fn stream(sound: &mut TimelineSound, [from, to]: [i64; 2]) -> TimelineStream {
    let span = TickSpan::new(Tick(from * MS), Tick(to * MS)).expect("ordered");
    sound.sound(span, shape(1_000, 1)).expect("a stream")
}

/// The next `count` values of `stream`, fewer at its end, read `piece` at a time.
fn take(stream: &mut TimelineStream, count: usize, piece: usize) -> Vec<f32> {
    let mut taken = Vec::new();
    let mut room = vec![9.0; piece];
    while taken.len() < count {
        let ask = piece.min(count - taken.len());
        let got = stream.read(&mut room[..ask]).expect("a mix never fails");
        if got == 0 {
            break;
        }
        taken.extend_from_slice(&room[..got]);
    }
    taken
}

#[test]
fn tracks_that_start_and_end_at_their_own_times_are_added_up() {
    let mut sound = together(vec![
        Fake::new(1, 0.25, [0, 10]),
        Fake::new(2, 0.5, [5, 15]),
        Fake::new(3, -0.125, [20, 30]),
    ]);
    let expected: Vec<f32> = [(0.25, 5), (0.75, 5), (0.5, 5), (0.0, 5), (-0.125, 10), (0.0, 10)]
        .into_iter()
        .flat_map(|(value, count)| std::iter::repeat_n(value, count))
        .collect();
    for piece in [1, 7, 40] {
        let heard = take(&mut stream(&mut sound, [0, 40]), 100, piece);
        assert_eq!(heard, expected, "read {piece} at a time, and it ends with its span");
    }
    let late = take(&mut stream(&mut sound, [8, 40]), 100, 40);
    assert_eq!(late, expected[8..], "from the middle of two tracks");
    assert!(held(&sound.shared.limited).is_empty(), "nothing went past full scale");
}

#[test]
fn one_more_track_makes_no_other_quieter() {
    let heard = |count: u64| {
        let lanes = (0..count).map(|track| Fake::new(track, 0.125, [0, 20])).collect();
        take(&mut stream(&mut together(lanes), [0, 20]), 20, 20)
    };
    for (count, sum) in [(1, 0.125), (2, 0.25), (8, 1.0)] {
        assert_eq!(heard(count), vec![sum; 20], "{count} tracks of 1/8");
    }
}

#[test]
fn a_sum_past_full_scale_is_turned_down_and_says_where() {
    // 0.75 alone, then 0.75 + 0.75 = 1.5 from 1 000 ms to 1 100 ms, then 0.75 alone again
    let mut sound = together(vec![Fake::new(1, 0.75, [0, 2_000]), Fake::new(2, 0.75, [1_000, 1_100])]);
    let heard = take(&mut stream(&mut sound, [0, 2_000]), 2_000, 10);
    assert!(heard.iter().all(|v| *v <= 1.0), "never past full scale");
    assert!(heard[..990].iter().all(|v| *v == 0.75), "bit for bit before");
    assert!(heard[1_002..1_098].iter().all(|v| (v - 1.0).abs() < 1e-6), "at full scale");
    assert!(heard[1_400..].iter().all(|v| *v == 0.75), "bit for bit after");
    let mix = TimelineMix {
        shared: Arc::clone(&sound.shared),
        lanes: Vec::new(),
        next: 0,
        left_out: BTreeSet::new(),
    };
    let is_limited = |ms: i64| mix.is_limited(Tick(ms * MS), Ticks(500 * MS));
    assert!(!is_limited(900), "not before");
    assert!(is_limited(1_050), "while it happens");
    assert!(is_limited(1_500), "and a moment after, so it can be read");
    assert!(!is_limited(1_900), "not for ever");
}

/// Reads on until no track is in trouble, and then `count` values more.
fn joined(sound: &TimelineSound, stream: &mut TimelineStream, count: usize) -> Vec<f32> {
    let since = Instant::now();
    while !held(&sound.shared.troubles).is_empty() {
        assert!(since.elapsed() < WAIT, "the late track came back");
        take(stream, 10, 10);
        std::thread::yield_now();
    }
    take(stream, count, count)
}

#[test]
fn a_slow_track_is_silent_says_so_and_holds_up_no_other() {
    let door = Arc::new(Door::default());
    let slow = Fake {
        door: Some(Arc::clone(&door)),
        ..Fake::new(2, 0.5, [0, i64::from(u32::MAX)])
    };
    let lanes = [Fake::new(1, 0.25, [0, i64::from(u32::MAX)]), slow].map(Arc::new);
    // waits for every track but the slow one
    let patience: Patience = Arc::new(|wait: &Wait<'_>| wait.missing != [TrackId(2)]);
    let mut sound = mixed(lanes, patience, threads());
    let mut stream = stream(&mut sound, [0, i64::from(u32::MAX)]);
    assert_eq!(take(&mut stream, 5_000, 100), vec![0.25; 5_000], "the other plays on without a gap");
    let troubles = held(&sound.shared.troubles).clone();
    assert_eq!(troubles, BTreeMap::from([(TrackId(2), Trouble::Slow)]));

    door.open();
    let heard = joined(&sound, &mut stream, 1);
    assert_eq!(heard, [0.75], "it is heard again once it keeps up");
}

#[test]
fn a_track_that_cannot_be_read_is_silent_and_says_why() {
    let broken = Fake { fails: true, ..Fake::new(2, 0.5, [0, 50]) };
    let mut sound = together(vec![Fake::new(1, 0.25, [0, 50]), broken]);
    assert_eq!(take(&mut stream(&mut sound, [0, 50]), 50, 10), vec![0.25; 50]);
    let troubles = held(&sound.shared.troubles).clone();
    assert_eq!(troubles.get(&TrackId(2)), Some(&Trouble::Unread(SoundError::Shape.to_string())));
    assert_eq!(troubles.len(), 1);
}

#[test]
fn a_track_without_a_reader_says_so() {
    let mut sound = together(vec![Fake::new(1, 0.25, [0, 50])]);
    sound.shared.readers.store(READERS_MAX, Ordering::Release);
    assert_eq!(take(&mut stream(&mut sound, [0, 50]), 10, 10), vec![0.0; 10]);
    assert_eq!(held(&sound.shared.troubles).get(&TrackId(1)), Some(&Trouble::TooMany));

    let refuses: Spawn = Arc::new(|_name: &str, _work: Box<dyn FnOnce() + Send>| Err(std::io::Error::other("out of threads")));
    let mut sound = mixed([Arc::new(Fake::new(1, 0.25, [0, 50]))], endless_patience(), refuses);
    assert_eq!(take(&mut stream(&mut sound, [0, 50]), 10, 10), vec![0.0; 10]);
    let troubles = held(&sound.shared.troubles).clone();
    assert!(
        matches!(troubles.get(&TrackId(1)), Some(Trouble::Unread(why)) if why.contains("out of threads")),
        "{troubles:?}"
    );
    assert_eq!(sound.shared.readers.load(Ordering::Acquire), 0, "its place is free again");
}

#[test]
fn a_take_is_heard_as_its_samples_come() {
    let take_of = Fake { grows: AtomicBool::new(true), ..Fake::new(2, 0.5, [10, 20]) };
    let lanes = [Fake::new(1, 0.25, [0, 100]), take_of].map(Arc::new);
    let live = Arc::clone(&lanes[1]);
    let mut sound = mixed(lanes, endless_patience(), threads());
    let mut stream = stream(&mut sound, [0, 100]);
    let expected: Vec<f32> = [(0.25, 10), (0.75, 10)].into_iter().flat_map(|(v, n)| std::iter::repeat_n(v, n)).collect();
    assert_eq!(take(&mut stream, 20, 20), expected, "up to its newest sample");
    live.end.store(60, Ordering::Release);
    assert_eq!(take(&mut stream, 40, 20), vec![0.75; 40], "what came meanwhile");
    live.grows.store(false, Ordering::Release);
    let end = take(&mut stream, 40, 20);
    assert_eq!(end[4..], [0.25; 36], "the other plays on after the take ended");
}

#[test]
fn a_track_left_out_is_not_read_until_it_is_heard_again() {
    let silent = Fake { is_heard: AtomicBool::new(false), ..Fake::new(2, 0.5, [0, 50]) };
    let lanes = [Fake::new(1, 0.25, [0, 50]), silent].map(Arc::new);
    let other = Arc::clone(&lanes[1]);
    let mut sound = mixed(lanes, endless_patience(), threads());
    let mut stream = stream(&mut sound, [0, 50]);
    assert_eq!(take(&mut stream, 20, 10), vec![0.25; 20]);
    other.is_heard.store(true, Ordering::Release);
    let rest = take(&mut stream, 30, 10);
    // the limiter took two samples ahead without it
    assert_eq!(rest[2..], [0.75; 28]);
}

#[test]
fn a_track_taken_out_falls_silent_and_a_new_one_joins() {
    let mut sound = together(vec![Fake::new(1, 0.25, [0, 50])]);
    let mut stream = stream(&mut sound, [0, 50]);
    assert_eq!(take(&mut stream, 10, 10), vec![0.25; 10]);
    let joins: Numbered = (9, Arc::new(Fake::new(2, 0.5, [0, 50])));
    held(&sound.shared.lanes).push(joins);
    assert_eq!(take(&mut stream, 20, 10)[2..], [0.75; 18]);
    held(&sound.shared.lanes).remove(0);
    assert_eq!(take(&mut stream, 20, 10)[2..], [0.5; 18]);
}

#[test]
fn sixteen_tracks_at_48_khz_play_every_sample() {
    let value = |track: u64| if track % 2 == 0 { 1.0 / 16.0 } else { -1.0 / 32.0 };
    let lanes = (0..16).map(|track| Fake::new(track, value(track), [i64::try_from(track).expect("few"), 1_000]));
    let mut sound = together(lanes.collect());
    let span = TickSpan::new(Tick(0), Tick(1_000 * MS)).expect("ordered");
    let mut stream = sound.sound(span, shape(48_000, 2)).expect("a stream");
    let heard = take(&mut stream, usize::MAX, 2_048);
    assert_eq!(heard.len(), 96_000, "a second, two channels");
    for (sample, values) in heard.chunks_exact(2).enumerate() {
        // one more track each millisecond
        let sounding = (sample as u64 / 48 + 1).min(16);
        let sum: f32 = (0..sounding).map(value).sum();
        assert_eq!(values, [sum, sum], "sample {sample}");
    }
    assert!(held(&sound.shared.troubles).is_empty());
}

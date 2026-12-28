//! Where the lanes of a mix put the sound they read ahead, each from a thread of its own, and the mix takes it (FILE-19).
//!
//! The mix waits for a lane that is late only as long as its [Patience] lasts. Then the lane is silent, and nobody waits
//! for it again until it is back: its reader leaves out what is past and opens the lane [LEAD] ahead of the mix.

use crate::SoundError;
use crate::lock::held;
use crate::reach::Reached;
use eventfull_core::TrackId;
use eventfull_sound::{SoundShape, TICKS_PER_SECOND};
use eventfull_time::{Tick, TickSpan};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use ww_si::units::Sample;
use ww_si::{Count, Millis};

/// Whether a mix waits on for lanes that are late.
pub type Patience = Arc<dyn Fn(&Wait<'_>) -> bool + Send + Sync>;

/// A mix that waits.
#[derive(Clone, Copy, Debug)]
pub struct Wait<'a> {
    /// The first track of each lane it waits for.
    pub missing: &'a [TrackId],
    /// How long it waited.
    pub waited: Duration,
    /// Whether it waits for its first samples, which every lane reads from a cold disk.
    pub is_first: bool,
}

/// How long a mix that plays waits for its first samples.
const FIRST_WAIT: Millis<u64> = Millis::new(400);
/// How long it waits for later ones: a player that reads half a second ahead does not run dry over it.
const NEXT_WAIT: Millis<u64> = Millis::new(100);

/// The patience of a mix that plays: a slow lane is left out before the others are heard to stop.
pub fn patience_of_play() -> Patience {
    Arc::new(|wait: &Wait<'_>| wait.waited < Duration::from(if wait.is_first { FIRST_WAIT } else { NEXT_WAIT }))
}

/// The patience of a mix that is written or compared: it waits for every lane, and gives the same each time.
pub fn endless_patience() -> Patience {
    Arc::new(|_wait: &Wait<'_>| true)
}

/// Why a track that should sound is silent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its samples come too slowly.
    Slow,
    /// As many tracks as can be read at once are read.
    TooMany,
    /// It cannot be read, and why.
    Unread(String),
}

impl core::fmt::Display for Trouble {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Slow => f.write_str("its samples are read too slowly to play with the others"),
            Self::TooMany => f.write_str("too many tracks sound at once"),
            Self::Unread(why) => write!(f, "it cannot be read: {why}"),
        }
    }
}

/// How often a wait looks again: how far a take that records reaches, and whether the mix waits on.
const LOOK: Millis<u64> = Millis::new(5);
/// How far ahead of the mix a lane that was late is opened again.
const LEAD: Millis<u32> = Millis::new(250);
/// How much of a lane is read ahead.
const HELD: Millis<u32> = Millis::new(500);
/// The fewest samples of a lane read ahead, whatever the rate: more than a mix takes at once.
const HELD_MIN: Count<Sample, u16> = Count::new(1 << 12);
/// Most samples of a lane read at once.
const READ_MAX: Count<Sample, u16> = Count::new(1 << 10);

/// The next values of a lane's sound; none at its end.
pub(crate) type Pour = Box<dyn FnMut(&mut [f32]) -> Result<usize, SoundError>>;

/// A lane as a mix reads it.
pub(crate) trait Lane: Send + Sync {
    /// Its tracks, the first one first.
    fn tracks(&self) -> Vec<TrackId>;
    /// How far it reaches now.
    fn reached(&self) -> Reached;
    /// Whether any of its tracks is heard.
    fn is_heard(&self) -> bool;
    /// Its sound over `span` at `shape`, silence where it has none.
    fn begin(&self, span: TickSpan, shape: SoundShape) -> Result<Pour, SoundError>;
}

/// The samples of a mix, numbered from its start.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Course {
    pub(crate) start: Tick,
    pub(crate) shape: SoundShape,
    /// How many samples past its reach the mix may ask a lane for: its limiter looks ahead.
    pub(crate) ahead: u64,
}

impl Course {
    fn rate(&self) -> i128 {
        i128::from(self.shape.rate.get())
    }

    pub(crate) fn channels(&self) -> usize {
        usize::from(self.shape.channels.get())
    }

    /// The samples of `time`.
    pub(crate) fn samples(&self, time: Millis<u32>) -> Count<Sample, u64> {
        Count::new(u64::from(self.shape.rate.get()) * u64::from(time.get()) / 1_000)
    }

    /// The samples before `at`: the number of the first one at `at` or after it.
    pub(crate) fn before(&self, at: Tick) -> u64 {
        let ticks = i128::from(at.0) - i128::from(self.start.0);
        let samples = crate::track::div_ceil(ticks.max(0) * self.rate(), i128::from(TICKS_PER_SECOND));
        u64::try_from(samples).unwrap_or(u64::MAX)
    }

    /// The tick of `sample`, rounded down.
    pub(crate) fn tick(&self, sample: u64) -> Tick {
        let ticks = i128::from(sample) * i128::from(TICKS_PER_SECOND) / self.rate();
        Tick(i64::try_from(i128::from(self.start.0) + ticks).unwrap_or(i64::MAX))
    }

    /// The last sample at or before `sample` that stands on a whole tick. A lane opened there gives its samples at
    /// exactly the times of the mix.
    pub(crate) fn whole(&self, sample: u64) -> u64 {
        let step = u64::from(self.shape.rate.get()) / gcd(u64::from(self.shape.rate.get()), TICKS_PER_SECOND.unsigned_abs());
        sample - sample % step
    }
}

/// The greatest common divisor of `a` and `b`, both above 0.
const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// What a lane has read ahead.
struct Ring {
    track: TrackId,
    values: VecDeque<f32>,
    /// The number of its first sample.
    from: u64,
    reads: Reads,
    /// The mix went on without it.
    is_late: bool,
}

/// How a lane's reader stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reads {
    On,
    Ended,
    Failed(String),
}

impl Ring {
    /// Just after its last sample.
    fn end(&self, channels: usize) -> u64 {
        self.from + (self.values.len() / channels) as u64
    }

    /// Drops its samples before `at`.
    fn drop_before(&mut self, at: u64, channels: usize) {
        let gone = usize::try_from(at.saturating_sub(self.from)).unwrap_or(usize::MAX);
        let gone = gone.min(self.values.len() / channels);
        self.values.drain(..gone * channels);
        self.from += gone as u64;
    }

    /// Adds its samples from `at` on to `room`; whether it had them all.
    fn add_to(&mut self, room: &mut [f32], at: u64, channels: usize) -> bool {
        self.drop_before(at, channels);
        let skipped = usize::try_from(self.from.saturating_sub(at)).unwrap_or(usize::MAX).saturating_mul(channels);
        let whole = room.len();
        let room = room.get_mut(skipped..).unwrap_or_default();
        let given = room.len().min(self.values.len());
        for (sum, value) in room.iter_mut().zip(self.values.drain(..given)) {
            // a file of floats may hold anything
            *sum += if value.is_finite() { value } else { 0.0 };
        }
        self.from += (given / channels) as u64;
        given == whole
    }
}

/// The rings of a mix.
struct Rings {
    /// The first sample the mix still needs.
    at: u64,
    is_stopped: bool,
    lanes: BTreeMap<u64, Ring>,
}

/// The shelf between the readers of the lanes and their mix.
pub(crate) struct Shelf {
    course: Course,
    rings: Mutex<Rings>,
    /// A reader put something down, or ended.
    filled: Condvar,
    /// The mix took something, or a lane is not wanted any more.
    emptied: Condvar,
}

/// What a reader does next.
enum Turn {
    /// Nobody wants it any more, or it is at its end.
    Gone,
    /// It looks how far its lane reaches.
    Look,
    /// It is late: it reads on from this sample.
    From(u64),
    /// It reads this many samples.
    Read(usize),
}

impl Shelf {
    pub(crate) fn new(course: Course) -> Self {
        let rings = Rings { at: 0, is_stopped: false, lanes: BTreeMap::new() };
        Self {
            course,
            rings: Mutex::new(rings),
            filled: Condvar::new(),
            emptied: Condvar::new(),
        }
    }

    fn rings(&self) -> MutexGuard<'_, Rings> {
        held(&self.rings)
    }

    /// Makes room for the lane `number` of the first track `track`, whose reader starts at `from`.
    pub(crate) fn open(&self, number: u64, track: TrackId, from: u64) {
        let ring = Ring {
            track,
            values: VecDeque::new(),
            from,
            reads: Reads::On,
            is_late: false,
        };
        self.rings().lanes.insert(number, ring);
    }

    /// Takes the lane `number` off: its reader ends.
    pub(crate) fn close(&self, number: u64) {
        self.rings().lanes.remove(&number);
        self.emptied.notify_all();
    }

    /// Ends every reader.
    pub(crate) fn stop(&self) {
        // called as the mix is dropped, maybe in a panic: a second one would end the process
        self.rings.lock().unwrap_or_else(PoisonError::into_inner).is_stopped = true;
        self.emptied.notify_all();
    }

    /// Says that the lane `number` cannot be read.
    pub(crate) fn fail(&self, number: u64, why: String) {
        if let Some(ring) = self.rings().lanes.get_mut(&number) {
            ring.reads = Reads::Failed(why);
        }
        self.filled.notify_all();
    }

    /// Adds the sound of every lane from sample `at` on to `room`, once they have it or `patience` ends. The lanes in
    /// trouble, by their numbers.
    pub(crate) fn mix(&self, at: u64, room: &mut [f32], patience: &Patience) -> BTreeMap<u64, Trouble> {
        let channels = self.course.channels();
        let end = at + (room.len() / channels) as u64;
        let since = Instant::now();
        let mut rings = self.rings();
        rings.at = at;
        loop {
            let is_missing = |ring: &Ring| ring.reads == Reads::On && !ring.is_late && ring.end(channels) < end;
            let missing: Vec<TrackId> = rings.lanes.values().filter(|ring| is_missing(ring)).map(|ring| ring.track).collect();
            if missing.is_empty() {
                break;
            }
            let wait = Wait { missing: &missing, waited: since.elapsed(), is_first: at == 0 };
            if !patience(&wait) {
                rings.lanes.values_mut().filter(|ring| is_missing(ring)).for_each(|ring| ring.is_late = true);
                break;
            }
            rings = self
                .filled
                .wait_timeout(rings, LOOK.into())
                .expect("a reader never panics while it holds the shelf")
                .0;
        }
        let mut troubles = BTreeMap::new();
        for (number, ring) in &mut rings.lanes {
            let is_whole = ring.add_to(room, at, channels);
            ring.is_late &= !is_whole;
            match &ring.reads {
                Reads::Failed(why) => {
                    troubles.insert(*number, Trouble::Unread(why.clone()));
                }
                Reads::On if ring.is_late => {
                    troubles.insert(*number, Trouble::Slow);
                }
                Reads::On | Reads::Ended => {}
            }
        }
        rings.at = end;
        drop(rings);
        self.emptied.notify_all();
        troubles
    }

    /// What the reader of the lane `number` does next: it stands at sample `at`, and its lane holds sound up to `limit`,
    /// an end that moves on where it `grows`.
    fn turn(&self, number: u64, at: u64, (limit, grows): (u64, bool)) -> Turn {
        let channels = self.course.channels();
        let held_max = self.course.samples(HELD).get().max(HELD_MIN.get().into());
        let mut rings = self.rings();
        loop {
            let (needed, is_stopped) = (rings.at, rings.is_stopped);
            let Some(ring) = rings.lanes.get_mut(&number).filter(|_| !is_stopped) else {
                return Turn::Gone;
            };
            if at >= limit && !grows {
                ring.reads = Reads::Ended;
                self.filled.notify_all();
                return Turn::Gone;
            }
            if ring.is_late && at < needed {
                let from = self.course.whole(needed.saturating_add(self.course.samples(LEAD).get()));
                ring.values.clear();
                ring.from = from;
                return Turn::From(from);
            }
            ring.drop_before(needed, channels);
            let held = ring.end(channels) - ring.from;
            if at < limit && held < held_max {
                let most = (limit - at).min(held_max - held).min(u64::from(READ_MAX.get()));
                return Turn::Read(usize::try_from(most).unwrap_or(usize::MAX));
            }
            if at >= limit {
                let waited = self.emptied.wait_timeout(rings, LOOK.into());
                drop(waited.expect("the mix never panics while it holds the shelf"));
                return Turn::Look;
            }
            rings = self.emptied.wait(rings).expect("the mix never panics while it holds the shelf");
        }
    }

    /// Puts `values` of the lane `number` down.
    fn put(&self, number: u64, values: &[f32]) {
        if let Some(ring) = self.rings().lanes.get_mut(&number) {
            ring.values.extend(values);
        }
        self.filled.notify_all();
    }

    /// Reads `lane`, the one of `number`, from sample `from` on until its end or until nobody wants it: the work of its
    /// thread.
    pub(crate) fn read(&self, number: u64, lane: &dyn Lane, from: u64) {
        if let Err(error) = self.pour(number, lane, from) {
            self.fail(number, error.to_string());
        }
    }

    fn pour(&self, number: u64, lane: &dyn Lane, from: u64) -> Result<(), SoundError> {
        let channels = self.course.channels();
        let mut room = vec![0.0; usize::from(READ_MAX.get()) * channels];
        let mut at = from;
        let mut sound = None;
        loop {
            let reached = lane.reached();
            // only a take that records is asked past where it is said to reach: it holds more than it says
            let ahead = if reached.grows { self.course.ahead } else { 0 };
            let limit = self.course.before(reached.span.end()).saturating_add(ahead);
            let samples = match self.turn(number, at, (limit, reached.grows)) {
                Turn::Gone => return Ok(()),
                Turn::Look => continue,
                Turn::From(sample) => {
                    (at, sound) = (sample, None);
                    continue;
                }
                Turn::Read(samples) => samples,
            };
            let pour = match &mut sound {
                Some(pour) => pour,
                None => sound.insert(self.begin(lane, at)?),
            };
            let values = room.get_mut(..samples * channels).unwrap_or_default();
            let given = poured(pour, values)?;
            at += (given / channels) as u64;
            self.put(number, values.get(..given).unwrap_or_default());
        }
    }

    /// Opens `lane` at sample `at`, with an end no tick reaches: a take that still records has none yet.
    fn begin(&self, lane: &dyn Lane, at: u64) -> Result<Pour, SoundError> {
        let from = self.course.tick(at);
        let span = TickSpan::new(from, crate::track::OPEN_END.max(from)).ok_or(SoundError::Span)?;
        lane.begin(span, self.course.shape)
    }
}

/// Fills `values` from `pour`; how many it gave. Past the end of its file a lane is silent to where it says it reaches.
fn poured(pour: &mut Pour, values: &mut [f32]) -> Result<usize, SoundError> {
    let given = pour(values)?;
    if given == 0 {
        values.fill(0.0);
        return Ok(values.len());
    }
    Ok(given)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::{NonZeroU16, NonZeroU32};

    fn course(rate: u32) -> Course {
        let shape = SoundShape {
            rate: NonZeroU32::new(rate).expect("not 0"),
            channels: NonZeroU16::MIN,
        };
        Course { start: Tick(7), shape, ahead: 0 }
    }

    #[test]
    fn a_lane_opens_only_at_samples_on_a_whole_tick() {
        // 48 000 samples are 10^9 ns: every third one stands on a whole one
        assert_eq!(course(48_000).whole(100), 99);
        assert_eq!(course(48_000).tick(99), Tick(7 + 2_062_500));
        assert_eq!(course(44_100).whole(1_000), 882);
        assert_eq!(course(44_100).tick(882), Tick(7 + 20_000_000));
    }

    #[test]
    fn the_samples_before_a_tick_are_those_that_start_before_it() {
        let course = course(48_000);
        assert_eq!(course.before(Tick(0)), 0, "before the start");
        assert_eq!(course.before(Tick(7)), 0);
        assert_eq!(course.before(Tick(8)), 1);
        assert_eq!(course.before(Tick(7 + 62_500)), 3);
        assert_eq!(course.before(Tick(7 + 62_501)), 4);
    }
}

//! Every lane of a timeline as one sound: all of them play together, each at its own time (FILE-19).
//!
//! The lanes are added up, never divided by how many they are, so one more track makes no other quieter; what goes past
//! full scale is turned down by a [Limiter]. Each lane that sounds is read ahead on a thread of its own ([Shelf]), so
//! one that reads slowly is silent and holds up no other.

use crate::limiter::Limiter;
use crate::lock::held;
use crate::reach::Reach;
use crate::shelf::{Course, Lane, Patience, Shelf, Trouble};
use crate::{LaneSound, SoundError};
use eventfull_core::TrackId;
use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use ww_si::units::Sample;
use ww_si::{Count, Millis};

/// Starts work that may block on a thread of this name.
pub type Spawn = Arc<dyn Fn(&str, Box<dyn FnOnce() + Send>) -> std::io::Result<()> + Send + Sync>;

/// Most lanes read at once, those of a sound just left counted until their threads end.
const READERS_MAX: usize = 128;
/// Most samples mixed at once.
const MIX_MAX: Count<Sample, u16> = Count::new(1 << 10);
/// How long before a lane starts its reader does.
const NEAR: Millis<u32> = Millis::new(1_000);
/// Most stretches turned down that are remembered, the last ones.
const LIMITED_MAX: usize = 64;

/// A lane with its number, which is never given twice in a mix.
type Numbered = (u64, Arc<dyn Lane>);

/// What a mix and its sound share.
struct Shared {
    lanes: Mutex<Vec<Numbered>>,
    spawn: Spawn,
    patience: Patience,
    /// The lanes read now.
    readers: Arc<AtomicUsize>,
    troubles: Mutex<BTreeMap<TrackId, Trouble>>,
    /// Where the sound was turned down, in the order it was read.
    limited: Mutex<VecDeque<TickSpan>>,
}

impl Shared {
    fn new(lanes: Vec<Numbered>, spawn: Spawn, patience: Patience) -> Self {
        Self {
            lanes: Mutex::new(lanes),
            spawn,
            patience,
            readers: Arc::default(),
            troubles: Mutex::default(),
            limited: Mutex::default(),
        }
    }
}

/// The lanes of a timeline that play together, to look at and to change while their [TimelineSound] plays.
pub struct TimelineMix {
    shared: Arc<Shared>,
    lanes: Vec<(u64, LaneSound)>,
    /// The number of the next lane.
    next: u64,
    left_out: BTreeSet<TrackId>,
}

impl core::fmt::Debug for TimelineMix {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let tracks: Vec<TrackId> = self.tracks().collect();
        f.debug_struct("TimelineMix").field("tracks", &tracks).finish_non_exhaustive()
    }
}

impl TimelineMix {
    /// `lanes` together, each read on a thread that `spawn` starts and waited for as `patience` says; none for no lane.
    pub fn new(lanes: Vec<LaneSound>, spawn: Spawn, patience: Patience) -> Option<Self> {
        if lanes.is_empty() {
            return None;
        }
        let mut mix = Self {
            shared: Arc::new(Shared::new(Vec::new(), spawn, patience)),
            lanes: Vec::new(),
            next: 0,
            left_out: BTreeSet::new(),
        };
        mix.renew(lanes);
        Some(mix)
    }

    /// The lanes of `lanes` that a play from `at` hears together.
    ///
    /// These are all of them but a take that records and ends before `at`: its samples come later than the playhead
    /// passes. Where nothing else stands at `at`, a take that ends at most `within` before it plays: the playhead waits
    /// there for its next samples (TL-376).
    pub fn heard_from(lanes: Vec<LaneSound>, at: Tick, within: Ticks) -> Vec<LaneSound> {
        let is_behind = |lane: &LaneSound| {
            let reached = lane.reach().now();
            reached.grows && reached.span.end() <= at
        };
        let is_near = |lane: &LaneSound| {
            let span = lane.span();
            !span.is_instant() && at.0.saturating_sub(span.end().0) <= within.0
        };
        let (behind, mut heard): (Vec<_>, Vec<_>) = lanes.into_iter().partition(is_behind);
        if !heard.iter().any(|lane| lane.span().contains(at)) {
            heard.extend(behind.into_iter().filter(is_near));
        }
        heard
    }

    /// Plays `lanes` from now on; whether they are others than before. A lane made of the same runs reads on without a
    /// break, a new one joins, and one that is gone falls silent.
    pub fn renew(&mut self, lanes: Vec<LaneSound>) -> bool {
        let mut before = std::mem::take(&mut self.lanes);
        let count = before.len();
        for lane in lanes {
            let kept = before.iter().position(|(_, had)| had.is_same(&lane)).map(|at| before.remove(at));
            let numbered = kept.unwrap_or_else(|| {
                lane.mix().leave_out(&self.left_out);
                self.next += 1;
                (self.next, lane)
            });
            self.lanes.push(numbered);
        }
        let is_changed = !before.is_empty() || self.lanes.len() != count;
        if is_changed {
            let shared = self.lanes.iter().map(|(number, lane)| -> Numbered { (*number, Arc::new(lane.clone())) });
            *held(&self.shared.lanes) = shared.collect();
        }
        is_changed
    }

    /// Their sound, for a player.
    pub fn sound(&self) -> TimelineSound {
        let info = |lane: &LaneSound| *lane.info();
        let infos = || self.lanes.iter().map(|(_, lane)| info(lane));
        // a mix has at least one lane as it is made; one left without any is silence
        let rate = infos().map(|info| info.rate).max().unwrap_or(core::num::NonZeroU32::MIN);
        let channels = infos().map(|info| info.channels).max().unwrap_or(core::num::NonZeroU16::MIN);
        TimelineSound {
            shared: Arc::clone(&self.shared),
            info: AudioInfo { rate, channels, length: None },
        }
    }

    /// How far they reach together: from the first one's start to the last one's end, or to where all takes that still
    /// record hold sound. None without a lane.
    pub fn reach(&self) -> Option<Reach> {
        self.lanes.iter().map(|(_, lane)| lane.reach().clone()).reduce(Reach::with)
    }

    /// Leaves the tracks of `out` silent and lets the others sound; whether that changed what is heard.
    ///
    /// What was read ahead sounds as it was: a player hears the change once it opens the sound anew.
    pub fn leave_out(&mut self, out: &BTreeSet<TrackId>) -> bool {
        if self.left_out == *out {
            return false;
        }
        self.left_out.clone_from(out);
        self.lanes.iter().fold(false, |is_changed, (_, lane)| lane.mix().leave_out(out) | is_changed)
    }

    /// Their tracks.
    pub fn tracks(&self) -> impl Iterator<Item = TrackId> + '_ {
        self.lanes.iter().flat_map(|(_, lane)| lane.tracks())
    }

    /// The tracks that sound at `at`: those with a run there that are neither left out nor in trouble.
    pub fn sounding(&self, at: Tick) -> BTreeSet<TrackId> {
        let mut sounding: BTreeSet<TrackId> = self.lanes.iter().flat_map(|(_, lane)| lane.sounding(at)).collect();
        let troubles = held(&self.shared.troubles);
        sounding.retain(|track| !troubles.contains_key(track));
        sounding
    }

    /// The tracks that should sound and do not, each with why.
    pub fn troubles(&self) -> BTreeMap<TrackId, Trouble> {
        held(&self.shared.troubles).clone()
    }

    /// Whether the sound was turned down at `at` or at most `within` before it, as it went past full scale.
    pub fn is_limited(&self, at: Tick, within: Ticks) -> bool {
        held(&self.shared.limited)
            .iter()
            .any(|span| span.start() <= at && at.0.saturating_sub(span.end().0) < within.0)
    }
}

/// The sound of a [TimelineMix], for a player: silence where none of its lanes sounds.
///
/// A lane that cannot be read, or not fast enough, never fails it: [TimelineMix::troubles] says so.
pub struct TimelineSound {
    shared: Arc<Shared>,
    info: AudioInfo,
}

impl core::fmt::Debug for TimelineSound {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TimelineSound").field("info", &self.info).finish_non_exhaustive()
    }
}

impl SoundRead for TimelineSound {
    type Error = SoundError;
    type Stream<'r> = TimelineStream;

    /// The highest rate and the most channels of its lanes.
    fn info(&self) -> &AudioInfo {
        &self.info
    }

    fn sound(&mut self, span: TickSpan, shape: SoundShape) -> Result<TimelineStream, SoundError> {
        held(&self.shared.limited).clear();
        held(&self.shared.troubles).clear();
        let limiter = Limiter::new(shape);
        let course = Course { start: span.start(), shape, ahead: limiter.ahead() as u64 };
        Ok(TimelineStream {
            shared: Arc::clone(&self.shared),
            shelf: Arc::new(Shelf::new(course)),
            course,
            begun: BTreeSet::new(),
            limiter,
            room: Vec::new(),
            mixed: 0,
            given: 0,
            total: course.before(span.end()),
        })
    }
}

/// The sound of a span of a [TimelineSound], read on in order.
pub struct TimelineStream {
    shared: Arc<Shared>,
    shelf: Arc<Shelf>,
    course: Course,
    /// The lanes whose readers were started.
    begun: BTreeSet<u64>,
    limiter: Limiter,
    /// The lanes' sum before the limiter.
    room: Vec<f32>,
    /// The next sample to take from the lanes: the limiter looks ahead of what is given.
    mixed: u64,
    /// The samples given.
    given: u64,
    /// The samples in the span.
    total: u64,
}

impl core::fmt::Debug for TimelineStream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TimelineStream")
            .field("start", &self.course.start)
            .field("given", &self.given)
            .finish_non_exhaustive()
    }
}

impl Drop for TimelineStream {
    fn drop(&mut self) {
        self.shelf.stop();
    }
}

/// A place among the lanes read at once.
struct Reader(Arc<AtomicUsize>);

impl Reader {
    /// None while [READERS_MAX] are read.
    fn of(readers: &Arc<AtomicUsize>) -> Option<Self> {
        let before = readers.fetch_add(1, Ordering::AcqRel);
        let reader = Self(Arc::clone(readers));
        // dropped, it gives its place back
        (before < READERS_MAX).then_some(reader)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl TimelineStream {
    /// Starts the readers of the lanes that sound among the next `samples` or soon after, and ends those of lanes that
    /// are gone; the lanes for which there is no reader left.
    fn follow(&mut self, lanes: &[Numbered], samples: Count<Sample, u64>) -> Vec<u64> {
        let gone = self.begun.iter().copied().filter(|begun| lanes.iter().all(|(number, _)| number != begun));
        for number in gone.collect::<Vec<_>>() {
            self.begun.remove(&number);
            self.shelf.close(number);
        }
        let near = self.mixed.saturating_add((samples + self.course.samples(NEAR)).get());
        let mut refused = Vec::new();
        for (number, lane) in lanes {
            if self.begun.contains(number) || !lane.is_heard() {
                continue;
            }
            let span = lane.reached().span;
            let (first, end) = (self.course.before(span.start()), self.course.before(span.end()));
            if first > near || end.saturating_add(self.course.ahead) <= self.mixed {
                continue;
            }
            match Reader::of(&self.shared.readers) {
                Some(reader) => self.begin((*number, lane), first, reader),
                None => refused.push(*number),
            }
        }
        refused
    }

    /// Starts the reader of `lane`, whose first sample is `first`.
    fn begin(&mut self, (number, lane): (u64, &Arc<dyn Lane>), first: u64, reader: Reader) {
        let Some(track) = lane.tracks().first().copied() else { return };
        let from = self.course.whole(self.mixed.max(first));
        self.begun.insert(number);
        self.shelf.open(number, track, from);
        let (shelf, lane) = (Arc::clone(&self.shelf), Arc::clone(lane));
        let work = move || {
            shelf.read(number, &*lane, from);
            drop(reader);
        };
        if let Err(error) = (self.shared.spawn)("sound-track", Box::new(work)) {
            self.shelf.fail(number, format!("its thread did not start: {error}"));
        }
    }

    /// Adds up the lanes over the next samples, `room` whole.
    fn mix(&mut self) {
        let lanes = held(&self.shared.lanes).clone();
        let samples = (self.room.len() / self.course.channels()) as u64;
        let refused = self.follow(&lanes, Count::new(samples));
        let mut troubles = self.shelf.mix(self.mixed, &mut self.room, &self.shared.patience);
        self.mixed += samples;
        troubles.extend(refused.into_iter().map(|number| (number, Trouble::TooMany)));
        let of_tracks = lanes.iter().filter_map(|(number, lane)| Some((lane.tracks(), troubles.get(number)?)));
        let of_tracks = of_tracks.flat_map(|(tracks, trouble)| tracks.into_iter().map(|track| (track, trouble.clone())));
        let of_tracks = of_tracks.collect();
        *held(&self.shared.troubles) = of_tracks;
    }

    /// Notes that the `samples` given next are turned down.
    fn note_limited(&self, samples: Count<Sample, u16>) {
        let end = self.given.saturating_add(samples.get().into());
        let (from, to) = (self.course.tick(self.given), self.course.tick(end));
        let mut limited = held(&self.shared.limited);
        let grown = limited.pop_back_if(|last| last.end() == from);
        if limited.len() >= LIMITED_MAX {
            limited.pop_front();
        }
        let from = grown.map_or(from, |last| last.start());
        let Some(span) = TickSpan::new(from, to) else { return };
        limited.push_back(span);
    }
}

impl SoundStream for TimelineStream {
    type Error = SoundError;

    fn shape(&self) -> SoundShape {
        self.course.shape
    }

    fn start(&self) -> Tick {
        self.course.start
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        let channels = self.course.channels();
        let left = usize::try_from(self.total - self.given).unwrap_or(usize::MAX);
        let samples = (out.len() / channels).min(left);
        // more than fit are more than are mixed at once
        let samples = Count::<Sample, u16>::new(u16::try_from(samples).map_or(MIX_MAX.get(), |samples| samples.min(MIX_MAX.get())));
        let Some(out) = out.get_mut(..usize::from(samples.get()) * channels).filter(|out| !out.is_empty()) else {
            return Ok(0);
        };
        self.room.clear();
        self.room.resize(self.limiter.lacks(samples) * channels, 0.0);
        self.mix();
        if self.limiter.pass(&self.room, out) {
            self.note_limited(samples);
        }
        self.given += u64::from(samples.get());
        Ok(out.len())
    }
}

#[cfg(test)]
mod tests;

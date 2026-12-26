//! How far a lane's sound reaches: its end moves on while a take on it still records.

use crate::TrackSound;
use eventfull_sound::TICKS_PER_SECOND;
use eventfull_time::{Tick, TickSpan};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use ww_si::Count;
use ww_si::units::Sample;

/// How far behind the newest sample of a take that still records its sound ends: a resampler reads a chunk ahead of
/// what it gives, and silence in place of samples still to come would be heard.
const BEHIND_NEWEST: Count<Sample, i64> = Count::new(4_096);

/// Where a lane's sound stands on the session's clock, asked anew at each look: its end moves on while a take on it
/// still records.
#[derive(Clone, Debug)]
pub struct Reach {
    start: Tick,
    /// Where the last of its closed runs ends.
    closed: Tick,
    /// The ends of the takes that recorded when the lane was opened.
    open: Vec<Arc<OpenEnd>>,
}

/// Where a lane's sound stands at one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    /// From its first sample to just after the last that can be played now.
    pub span: TickSpan,
    /// A take on it still records: the span's end moves on.
    pub grows: bool,
}

impl Reach {
    /// The reach of a lane that starts at `start`, whose closed runs end at `closed` at the latest and on which `open`
    /// still record.
    pub(crate) fn new(start: Tick, closed: Tick, open: impl IntoIterator<Item = TrackSound>) -> Self {
        let open = open.into_iter().map(|sound| Arc::new(OpenEnd::new(sound))).collect();
        Self { start, closed, open }
    }

    /// How far it reaches now, from memory; only the first look after a take ended reads where its last sample stands.
    ///
    /// While takes record, it is the end all of them hold sound up to, also where a file lies later on the lane.
    pub fn now(&self) -> Reached {
        let ends: Vec<(Tick, bool)> = self.open.iter().map(|end| end.now()).collect();
        let growing = ends.iter().filter(|(_, grows)| *grows).map(|(end, _)| *end).min();
        let whole = ends.iter().map(|(end, _)| *end).fold(self.closed, Ord::max);
        let end = growing.unwrap_or(whole).max(self.start);
        Reached {
            span: TickSpan::new(self.start, end).unwrap_or(TickSpan::instant(self.start)),
            grows: growing.is_some(),
        }
    }

    /// The reach over both lanes, which play together.
    pub(crate) fn with(mut self, other: Self) -> Self {
        self.start = self.start.min(other.start);
        self.closed = self.closed.max(other.closed);
        self.open.extend(other.open);
        self
    }
}

/// The end of a take that recorded when its lane was opened.
#[derive(Debug)]
struct OpenEnd {
    sound: TrackSound,
    /// The last end told while it records: it never goes back.
    told: AtomicI64,
    /// Just after its last sample, once it ended.
    ended: OnceLock<Tick>,
}

impl OpenEnd {
    fn new(sound: TrackSound) -> Self {
        let told = AtomicI64::new(sound.span().start().0);
        Self { sound, told, ended: OnceLock::new() }
    }

    /// Where it ends now, and whether it still records.
    fn now(&self) -> (Tick, bool) {
        if let Some(end) = self.ended.get() {
            return (*end, false);
        }
        if let Some(newest) = self.sound.newest() {
            let rate = i64::from(self.sound.rate().get());
            let behind = BEHIND_NEWEST.get().saturating_mul(TICKS_PER_SECOND) / rate;
            let end = newest.0.saturating_sub(behind);
            return (Tick(self.told.fetch_max(end, Ordering::AcqRel).max(end)), true);
        }
        let told = Tick(self.told.load(Ordering::Acquire));
        // a take that no longer reads ends where it was last said to; the read of its sound tells why
        let end = self.ended.get_or_init(|| self.sound.read_end().map_or(told, |end| end.max(told)));
        (*end, false)
    }
}

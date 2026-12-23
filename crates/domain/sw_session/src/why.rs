//! Why a device's track holds nothing at a time: its recording stopped before it, and why; or its device sent nothing
//! yet. The session remembers it while it runs: a project opened again does not say why its recordings ended.

use crate::run::Stretch;
use crate::tapes::Tapes;
use std::collections::VecDeque;
use sw_api_types::{RunId, SessionTime, TrackRef};

/// Most recorded stretches whose end the session remembers; past them the oldest is forgotten.
const STRETCHES_MAX: usize = 4_096;

/// Why a track stopped recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// A person or an agent stopped it.
    Asked,
    /// The session reached its memory limit.
    MemoryFull,
    /// Its recorder did not start.
    NotStarted,
}

impl Stopped {
    /// It as a sentence.
    pub fn text(self) -> &'static str {
        match self {
            Self::Asked => "Recording was stopped.",
            Self::MemoryFull => "Recording stopped at the session's memory limit.",
            Self::NotStarted => "The recorder did not start.",
        }
    }
}

/// A stretch a track recorded, and why it ended.
#[derive(Clone, Copy, Debug)]
struct Ended {
    track: TrackRef,
    since: SessionTime,
    until: SessionTime,
    why: Stopped,
}

/// The stretches recorded by this session that ended, the oldest first.
#[derive(Debug, Default)]
pub(crate) struct Stops(VecDeque<Ended>);

impl Stops {
    /// The `ended` stretches of `run` ended at `until`, because of `why`.
    pub(crate) fn note(&mut self, run: RunId, ended: &[Stretch], (until, why): (SessionTime, Stopped)) {
        for Stretch { track, since, .. } in ended {
            if self.0.len() >= STRETCHES_MAX {
                self.0.pop_front();
            }
            let track = TrackRef { run, track: *track };
            self.0.push_back(Ended { track, since: *since, until, why });
        }
    }

    /// Why `track` does not record at `at`: how its last stretch before then ended. `None` before its first one and
    /// within one.
    fn why(&self, track: TrackRef, at: SessionTime) -> Option<Stopped> {
        let begun = self.0.iter().filter(|ended| ended.track == track && ended.since.raw() <= at.raw());
        let last = begun.max_by_key(|ended| ended.since.raw())?;
        (last.until.raw() <= at.raw()).then_some(last.why)
    }
}

impl Tapes {
    /// Why `track` does not record at `at`; `None` while it records, before it first did, and where this session does
    /// not know.
    pub fn why_stopped(&self, track: TrackRef, at: SessionTime) -> Option<Stopped> {
        if self.live_since(track).is_some_and(|since| since.raw() <= at.raw()) {
            return None;
        }
        self.stops.why(track, at)
    }

    /// The source `track` waits for while it records, as its device's role and stream: `pw0 · uart[0].received`;
    /// `None` for a track that does not record. Whether an item came already the store says.
    pub fn waits_for(&self, track: TrackRef) -> Option<String> {
        self.live_since(track)?;
        let (_, run) = self.run(track.run)?;
        let device = run.devices.iter().find(|device| device.id == track.track)?;
        Some(format!("{} · {}", device.source.role, device.source.stream.name))
    }

    /// Since when the running recording writes `track`; `None` where it does not.
    fn live_since(&self, TrackRef { run, track }: TrackRef) -> Option<SessionTime> {
        let (_, run) = self.run(run)?;
        run.live.iter().find(|live| live.stretch.track == track).map(|live| live.stretch.since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::at;
    use sw_api_types::TrackId;

    const RUN: RunId = RunId { record: [1; 16], nonce: 1 };

    fn track(id: u32) -> TrackRef {
        TrackRef { run: RUN, track: TrackId(id) }
    }

    fn stretch(id: u32, since: i64) -> [Stretch; 1] {
        [Stretch { track: TrackId(id), since: at(since), open: None }]
    }

    #[test]
    fn a_track_says_how_its_last_stretch_before_a_time_ended() {
        let mut stops = Stops::default();
        stops.note(RUN, &stretch(1, 10), (at(20), Stopped::MemoryFull));
        stops.note(RUN, &stretch(1, 30), (at(40), Stopped::Asked));
        let why = |time| stops.why(track(1), at(time));
        assert_eq!(why(5), None, "it had not recorded yet");
        assert_eq!(why(15), None, "it recorded");
        assert_eq!(why(25), Some(Stopped::MemoryFull));
        assert_eq!(why(35), None, "it recorded again");
        assert_eq!(why(50), Some(Stopped::Asked));
        assert_eq!(stops.why(track(2), at(50)), None, "another track");
    }

    #[test]
    fn the_oldest_stretch_is_forgotten_past_the_limit() {
        let mut stops = Stops::default();
        stops.note(RUN, &stretch(1, 1), (at(2), Stopped::Asked));
        for _ in 0..STRETCHES_MAX {
            stops.note(RUN, &stretch(2, 3), (at(4), Stopped::Asked));
        }
        assert_eq!(stops.0.len(), STRETCHES_MAX);
        assert_eq!(stops.why(track(1), at(9)), None);
        assert_eq!(stops.why(track(2), at(9)), Some(Stopped::Asked));
    }
}

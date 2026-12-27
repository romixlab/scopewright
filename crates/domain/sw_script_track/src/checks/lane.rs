//! The lane of an analysis that a check reads (SCR-13).
//!
//! No tape holds such a lane, and its run is another each time it is computed. So a check names the lane by its track, which
//! stays, and keeps the steps that make it. Here its run of now is found, and how the lane stands to what was kept.

use crate::list::Held;
use crate::stage::TrackHost;
use std::sync::Arc;
use sw_api_types::{RunId, TimeRange, TrackRef};
use sw_items::check_source::CheckSourceOwned;
use sw_script_api::{CheckLaneOwned, CheckLaneStateOwned, EntryPlace};
use sw_scripts::ScriptedSession as _;

/// A part of a lane that an analysis made, one per recording it reads.
#[derive(Debug, Clone)]
pub struct ComputedPart {
    /// The run and the track it shows.
    pub output: TrackRef,
    /// The recording it comes from, and the steps between.
    pub source: CheckSourceOwned,
    /// Whether one of these steps works on what is there now.
    pub is_computing: bool,
}

/// The lane a check reads, as it was kept and as it is.
#[derive(Debug, Clone)]
pub(crate) struct LaneRead {
    stored: CheckSourceOwned,
    /// None once the lane is gone.
    parts: Vec<ComputedPart>,
}

impl LaneRead {
    /// What `held` reads among the parts `computed` of all lanes; `None` for one that reads a recording.
    pub(crate) fn of(held: &Held, computed: &[ComputedPart]) -> Option<Self> {
        let stored = held.shown.source.clone().filter(|_| held.is_on_lane())?;
        let of_lane = computed.iter().filter(|part| Some(part.output.track) == held.shown.on);
        Some(Self { stored, parts: of_lane.cloned().collect() })
    }

    /// The part that lies in `range` of `session`, else the first; `None` once the lane is gone.
    pub(crate) fn part<H: TrackHost>(&self, session: &H::Session, range: TimeRange) -> Option<&ComputedPart> {
        best::<H>(session, &self.parts.iter().collect::<Vec<_>>(), range)
    }

    /// The part over the recording the check was put on, else the first.
    pub(crate) fn now(&self) -> Option<&ComputedPart> {
        self.same().or_else(|| self.parts.first())
    }

    fn same(&self) -> Option<&ComputedPart> {
        self.parts.iter().find(|part| part.source.run == self.stored.run)
    }

    pub(crate) fn is_computing(&self) -> bool {
        self.parts.iter().any(|part| part.is_computing)
    }

    /// Whether a person took one of the steps out of the project, as was kept then.
    pub(crate) fn was_removed(&self) -> bool {
        self.stored.removed.is_some()
    }

    /// The recording that the part written to `run` comes from.
    pub(crate) fn recording_of(&self, run: RunId) -> Option<RunId> {
        self.parts.iter().find(|part| part.output.run == run).map(|part| part.source.run)
    }

    /// The lane as the commands say it.
    pub(crate) fn told(&self) -> CheckLaneOwned {
        let is_other = self.same().is_some_and(|part| part.source.steps != self.stored.steps);
        let state = match self.now() {
            None => CheckLaneStateOwned::Gone,
            Some(_) if is_other => CheckLaneStateOwned::Changed { was: self.stored.name.clone() },
            Some(_) => CheckLaneStateOwned::AsPut,
        };
        let name = self.now().map_or(&self.stored.name, |part| &part.source.name);
        CheckLaneOwned { name: name.clone(), state }
    }

    /// Why the check cannot run; `None` while the lane is there.
    pub(crate) fn why_gone(&self) -> Option<String> {
        if !self.parts.is_empty() {
            return None;
        }
        let name = self.stored.name.as_str();
        Some(if self.was_removed() {
            format!("the lane it reads was removed: {name}. Undo that and the check is back")
        } else {
            format!("the lane it reads is not in this project now: {name}. Run that analysis again and the check is back")
        })
    }
}

/// What makes the lane of `place` in `session`; `None` for a place on no lane of an analysis. `was` is the entry that
/// moves there: one that stays on its lane keeps what is known of it when the lane is gone.
pub(crate) fn source_at<H: TrackHost>(
    host: &Arc<H>,
    session: &H::Session,
    (place, was): (EntryPlace, Option<&Held>),
) -> Option<CheckSourceOwned> {
    let EntryPlace::OnTrack { track, range } = place else {
        return None;
    };
    let was = was.filter(|was| was.is_on_lane() && was.shown.on == Some(track.track));
    let computed = host.computed(session);
    let is_there = |part: &&ComputedPart| {
        // a place may name the run of now, or the recording, as the list of the entries does
        let is_named = track.run == part.output.run || track.run == part.source.run;
        part.output.track == track.track && (is_named || was.is_some())
    };
    let parts: Vec<_> = computed.iter().filter(is_there).collect();
    let now = best::<H>(session, &parts, range).map(|part| part.source.clone());
    now.or_else(|| was?.shown.source.clone())
}

/// The one of `parts` whose recording lies in `range`, else the first.
fn best<'a, H: TrackHost>(session: &H::Session, parts: &[&'a ComputedPart], range: TimeRange) -> Option<&'a ComputedPart> {
    let lies = parts.iter().find(|part| lies_in::<H>(session, part.source.run, range));
    lies.or(parts.first()).copied()
}

/// Whether the recording `run` of `session` has a stretch in `range`.
pub(super) fn lies_in<H: TrackHost>(session: &H::Session, run: RunId, range: TimeRange) -> bool {
    let tapes = session.tapes();
    tapes
        .run(run)
        .is_some_and(|(_, run)| run.start() < range.end && run.end().is_none_or(|ended| ended > range.start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::TrackId;
    use sw_items::check_source::CheckStepOwned;
    use ww_api::prelude::MaxLen;

    fn run(nonce: u64) -> RunId {
        RunId { record: [1; 16], nonce }
    }

    fn source(name: &str, setting: u8, removed: Option<u32>) -> CheckSourceOwned {
        let step = CheckStepOwned {
            producer: MaxLen::new("eventfull_rate".to_owned()).expect("short"),
            settings: MaxLen::new(vec![setting]).expect("short"),
            track: TrackId(2),
        };
        CheckSourceOwned {
            name: MaxLen::new(name.to_owned()).expect("short"),
            run: run(1),
            steps: MaxLen::new(vec![step]).expect("one"),
            removed,
        }
    }

    fn part(source: CheckSourceOwned) -> ComputedPart {
        let output = TrackRef { run: run(9), track: TrackId(3) };
        ComputedPart { output, source, is_computing: false }
    }

    #[test]
    fn a_lane_says_whether_it_is_as_it_was() {
        let read = |parts| LaneRead { stored: source("Rate, per 1 s", 1, None), parts };
        let told = |lane: &LaneRead| (lane.told().name.to_string(), lane.told().state);
        let same = read(vec![part(source("Rate, per 1 s", 1, None))]);
        assert_eq!(told(&same), ("Rate, per 1 s".to_owned(), CheckLaneStateOwned::AsPut));
        assert_eq!((same.why_gone(), same.recording_of(run(9))), (None, Some(run(1))));

        let renamed = read(vec![part(source("Rate, window 1 s", 1, None))]);
        assert_eq!(
            renamed.told().state,
            CheckLaneStateOwned::AsPut,
            "a new neighbour renames a lane and changes nothing"
        );

        let was = MaxLen::new("Rate, per 1 s".to_owned()).expect("short");
        let other = read(vec![part(source("Rate, per 2 s", 2, None))]);
        assert_eq!(told(&other), ("Rate, per 2 s".to_owned(), CheckLaneStateOwned::Changed { was }));
    }

    #[test]
    fn a_lane_that_is_gone_says_what_brings_it_back() {
        let gone = |removed| LaneRead { stored: source("Rate, per 1 s", 1, removed), parts: Vec::new() };
        assert_eq!(gone(None).told().state, CheckLaneStateOwned::Gone);
        let why = |removed| gone(removed).why_gone().expect("a reason");
        assert!(why(Some(0)).contains("was removed: Rate, per 1 s. Undo"), "{}", why(Some(0)));
        assert!(why(None).contains("Run that analysis again"), "{}", why(None));
    }
}

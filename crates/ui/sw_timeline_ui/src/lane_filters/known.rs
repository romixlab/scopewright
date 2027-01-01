//! What the tracks offer a filter, read once a menu or the field asks for it, never on the thread that draws.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::TrackId;
use sw_commands::Commands;
use sw_filter_ui::Name;
use sw_lane_filter::Fields;
use sw_panels::{Api, Started};

/// The name of the work that reads them.
const TASK: &str = "timeline.filter_fields";
/// Most tracks read at once.
const READS_MAX: usize = 4;

/// What a track offers.
#[derive(Debug)]
pub(super) struct Offered {
    pub(super) fields: Fields,
    /// The names of its fields, as the line of the filter offers them.
    pub(super) names: Vec<Name>,
}

/// What a track offers, or why it takes no filter.
pub(super) type Answer = Result<Arc<Offered>, Arc<str>>;

/// What a filter is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    /// The lane dims what does not match.
    Dim,
    /// What matches goes to a new track (TL-265).
    Track,
}

/// What a track offers for each [Goal].
struct Answers {
    dim: Answer,
    track: Answer,
}

impl Answers {
    fn of(&self, goal: Goal) -> &Answer {
        match goal {
            Goal::Dim => &self.dim,
            Goal::Track => &self.track,
        }
    }
}

/// The fields of a track for each [Goal], as the session gives them.
struct Found {
    dim: Result<Fields, String>,
    track: Result<Fields, String>,
}

#[derive(Default)]
struct Read {
    /// Each with the version of the project it was read at.
    answers: BTreeMap<TrackId, (u64, Answers)>,
    /// The tracks asked for since the last frame.
    wanted: BTreeSet<TrackId>,
}

/// What is known, shared with the menus that the timeline draws.
#[derive(Clone, Default)]
pub(super) struct Known(Arc<Mutex<Read>>);

/// The reads on their way.
pub(super) struct Reads {
    started: Started<(TrackId, u64, Found)>,
    /// The tracks they are of.
    waits: BTreeSet<TrackId>,
}

impl Default for Reads {
    fn default() -> Self {
        Self { started: Started::with_max(READS_MAX), waits: BTreeSet::new() }
    }
}

impl Known {
    fn lock(&self) -> MutexGuard<'_, Read> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `track` offers for `goal`, as last read; `None` before it was, which has it read.
    pub(super) fn of(&self, track: TrackId, goal: Goal) -> Option<Answer> {
        let mut read = self.lock();
        read.wanted.insert(track);
        read.answers.get(&track).map(|(_, answers)| answers.of(goal).clone())
    }

    /// Has the tracks that offered nothing read again once they are asked for: their items may have names by now.
    pub(super) fn retry(&self) {
        for (version, answers) in self.lock().answers.values_mut() {
            if answers.dim.is_err() || answers.track.is_err() {
                *version = u64::MAX;
            }
        }
    }

    /// Has `track` read again: its items may have more names by now.
    pub(super) fn again(&self, track: TrackId) {
        let mut read = self.lock();
        if let Some((version, _)) = read.answers.get_mut(&track) {
            *version = u64::MAX;
        }
        read.wanted.insert(track);
    }

    /// Takes what was read, and has read what was asked for since and is not known as of now, through `api`.
    pub(super) fn follow(&self, reads: &mut Reads, (api, commands): (&Api, &Commands)) {
        for done in reads.started.poll() {
            match done {
                Ok((track, version, found)) => {
                    reads.waits.remove(&track);
                    let answers = Answers { dim: answer(found.dim), track: answer(found.track) };
                    self.lock().answers.insert(track, (version, answers));
                }
                // which one it was is not known: those still wanted are asked again
                Err(_) => reads.waits.clear(),
            }
        }
        let version = commands.captures().store().project().version();
        let mut read = self.lock();
        let wanted = std::mem::take(&mut read.wanted);
        let is_old = |track: &TrackId| read.answers.get(track).is_none_or(|(of, _)| *of != version);
        for track in wanted.into_iter().filter(is_old) {
            if reads.waits.contains(&track) {
                continue;
            }
            let commands = commands.clone();
            let read = move |_caller| async move {
                let of = commands.clone();
                let found = move || Found { dim: of.filter_fields(track), track: of.range_fields(track) };
                Ok((track, version, commands.blocking(TASK, found).await?))
            };
            // more than READS_MAX: the next frame asks again
            if reads.started.start(|| sw_panels::spawn(api, TASK, read)).is_ok() {
                reads.waits.insert(track);
            }
        }
    }
}

fn answer(fields: Result<Fields, String>) -> Answer {
    let fields = fields.map_err(Arc::<str>::from)?;
    let names = fields.offered().iter().map(|field| Name { text: field.name.clone(), about: field.about.clone() });
    Ok(Arc::new(Offered { names: names.collect(), fields }))
}

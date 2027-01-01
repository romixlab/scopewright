//! The filters of lanes at work (TL-380): the items of a lane that match are drawn as they are, the rest dimmed.
//!
//! [Fields] is what the items of a track offer a filter, and reads its text. [LaneFilters] keeps one thread for each lane
//! with a filter. It judges the runs of the lane, the visible part first, and goes on as they grow. Its results are
//! snapshots, so a window that draws waits for no lock that a judging thread holds for long.
//!
//! [Watch] asks the same filter of the items of a recording as they come, for an entry that waits for one (SCR-15).

mod fields;
mod judge;
mod open;
mod results;
mod todo;
mod tried;
mod watch;
mod worker;

pub use fields::{Fields, Keep, NotFilterable, Offered};
pub use results::{Counts, LaneResult};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use sw_api_types::{RunId, SessionId, TrackId, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::Store;
use sw_dbc::Database;
pub use sw_looks::{Listening, Wake};
use sw_script::Language;
use sw_session_host::lock::locked;
use sw_track_reads::Placed;
use tried::Changes;
pub use tried::TriedFilter;
pub use watch::{Watch, Watched};
use worker::Worker;

/// Most lanes with a filter in one project: each has a thread.
pub const LANES_MAX: usize = 32;

/// Where the filters of a session read. It holds the session weakly: one that closed gives nothing more.
pub trait Source: Send + Sync {
    /// The store of the session; `None` once it closed.
    fn store(&self) -> Option<Arc<Store>>;

    /// The runs that draw on the lane of `track`, in their order.
    fn runs(&self, track: TrackId) -> Vec<RunId>;

    /// The track `track` to read, as it is now.
    ///
    /// # Errors
    ///
    /// Why it does not read, in words.
    fn open(&self, track: TrackRef) -> Result<Placed, String>;

    /// The language of the expressions; `None` in an app without scripts.
    fn language(&self) -> Option<Arc<dyn Language>>;

    /// The DBC file that names the signals of the received frames on the track `frames`; `None` where the project has none for it. While
    /// the file stays the same, so does the [Arc].
    ///
    /// # Errors
    ///
    /// Why the file it has does not read, in words.
    fn database(&self, frames: TrackRef) -> Result<Option<Arc<Database>>, String>;
}

/// The filters of the lanes of every open session.
#[derive(Default)]
pub struct LaneFilters {
    lanes: Mutex<HashMap<(SessionId, TrackId), Worker>>,
    /// The revision, and the version of the project, that the lanes of a session follow.
    followed: Mutex<HashMap<SessionId, (u64, u64)>>,
    changes: Arc<Changes>,
}

/// Which items of a run are judged again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Again {
    /// Those of these numbers: they changed.
    Items(Range<u64>),
    /// Those whose numbers are not final: another item may have the number of one that was judged.
    Open,
}

/// How the filter of a lane stands.
#[derive(Clone, Debug)]
pub struct LaneState {
    /// Its text.
    pub text: Arc<str>,
    /// What was judged so far; `None` before the first piece.
    pub result: Option<LaneResult>,
    /// Whether a part of it runs as a script for the items that its other parts do not settle, which takes far longer.
    pub is_slow: bool,
    /// Why it judges nothing, in words; `None` while it works.
    pub fault: Option<Arc<str>>,
}

impl LaneFilters {
    /// Has the lanes of `session` filtered as `kept` says and no others. A lane whose text is the same goes on, and looks
    /// whether what names its fields changed. It costs nothing while the project stays at `version` and nothing
    /// [Self::moved], so a window calls it with every frame.
    pub fn follow(
        &self,
        (session, version): (SessionId, u64),
        kept: impl FnOnce() -> BTreeMap<TrackId, String>,
        source: impl FnOnce() -> Arc<dyn Source>,
    ) {
        let now = (self.changes.revision(), version);
        if locked(&self.followed).get(&session) == Some(&now) {
            return;
        }
        let (mut kept, source) = (kept(), source());
        self.changes.put_tried(session, &mut kept, LANES_MAX);
        let mut lanes = locked(&self.lanes);
        lanes.retain(|(of, track), worker| *of != session || kept.get(track).is_some_and(|text| *text == *worker.text()));
        for (track, text) in kept.iter().take(LANES_MAX) {
            let begin = || Worker::start(*track, text, Arc::clone(&source), Arc::clone(&self.changes.wakes));
            // one that waits, as for a language the app got since, looks again
            lanes.entry((session, *track)).and_modify(|worker| worker.look_again()).or_insert_with(begin);
        }
        drop(lanes);
        locked(&self.followed).insert(session, now);
        self.changes.wakes.wake();
    }

    /// Has the lane of `track` show `text` in place of the filter it has, until what this returns is dropped. No project
    /// keeps it, so it is no step to undo: it is a filter while a person types it.
    pub fn try_text(&self, session: SessionId, track: TrackId, text: String) -> TriedFilter {
        TriedFilter::new(&self.changes, (session, track), text)
    }

    /// Says that a filter was set, taken off, undone, or may be read otherwise now.
    pub fn moved(&self) {
        self.changes.moved();
    }

    /// How the filter of the lane of `track` stands; `None` for a lane without one.
    pub fn state(&self, session: SessionId, track: TrackId) -> Option<LaneState> {
        locked(&self.lanes).get(&(session, track)).map(Worker::state)
    }

    /// How the filters of the lanes of `session` stand.
    pub fn states(&self, session: SessionId) -> Vec<(TrackId, LaneState)> {
        let lanes = locked(&self.lanes);
        let own = lanes.iter().filter(|((of, _), _)| *of == session);
        own.map(|((_, track), worker)| (*track, worker.state())).collect()
    }

    /// Judges the items of `session` that start in `range` before the others: it is what the window shows.
    pub fn look_first(&self, session: SessionId, range: &Range<Tick>) {
        for (_, worker) in locked(&self.lanes).iter().filter(|((of, _), _)| *of == session) {
            worker.look_first(range.clone());
        }
    }

    /// Judges the items `again` of `run` on the lane of `track` again.
    pub fn judge_again(&self, session: SessionId, (track, run): (TrackId, RunId), again: Again) {
        if let Some(worker) = locked(&self.lanes).get(&(session, track)) {
            worker.judge_again(run, again);
        }
    }

    /// Ends the filters of `session`, whose project closed.
    pub fn forget(&self, session: SessionId) {
        locked(&self.lanes).retain(|(of, _), _| *of != session);
        locked(&self.followed).remove(&session);
        self.changes.wakes.wake();
    }

    /// Runs `wake` after each new result, on any thread, until the [Listening] is dropped.
    pub fn listen(&self, wake: Wake) -> Listening {
        self.changes.wakes.listen(wake)
    }
}

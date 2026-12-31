//! The filters of lanes at work (TL-380): the items of a lane that match are drawn as they are, the rest dimmed.
//!
//! [Fields] is what the items of a track offer a filter, and reads its text. [LaneFilters] keeps one thread for each lane
//! with a filter. It judges the runs of the lane, the visible part first, and goes on as they grow. Its results are
//! snapshots, so a window that draws waits for no lock that a judging thread holds for long.

mod fields;
mod judge;
mod results;
mod todo;
mod worker;

pub use fields::{Fields, NotFilterable, Offered};
pub use results::{Counts, LaneResult};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use sw_api_types::{RunId, SessionId, TrackId, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::Store;
use sw_dbc::Database;
use sw_looks::Wakes;
pub use sw_looks::{Listening, Wake};
use sw_script::Language;
use sw_session_host::lock::locked;
use sw_track_reads::Placed;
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

    /// The DBC file that names the signals of the frames of `track`; `None` where the project has none for it.
    ///
    /// # Errors
    ///
    /// Why the file it has does not read, in words.
    fn database(&self, track: TrackRef) -> Result<Option<Arc<Database>>, String>;
}

/// The filters of the lanes of every open session.
#[derive(Default)]
pub struct LaneFilters {
    lanes: Mutex<HashMap<(SessionId, TrackId), Worker>>,
    wakes: Arc<Wakes>,
}

/// How the filter of a lane stands.
#[derive(Clone, Debug)]
pub struct LaneState {
    /// Its text.
    pub text: Arc<str>,
    /// What was judged so far; `None` before the first piece.
    pub result: Option<LaneResult>,
    /// Why it judges nothing, in words; `None` while it works.
    pub fault: Option<Arc<str>>,
}

impl LaneFilters {
    /// Has the lanes of `session` filtered as `kept` says and no others. A lane whose text is the same goes on.
    pub fn follow(&self, session: SessionId, kept: &BTreeMap<TrackId, String>, source: &Arc<dyn Source>) {
        let mut lanes = locked(&self.lanes);
        lanes.retain(|(of, track), worker| *of != session || kept.get(track).is_some_and(|text| *text == *worker.text()));
        for (track, text) in kept.iter().take(LANES_MAX) {
            let begin = || Worker::start(*track, text, Arc::clone(source), Arc::clone(&self.wakes));
            lanes.entry((session, *track)).or_insert_with(begin);
        }
        drop(lanes);
        self.wakes.wake();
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

    /// Judges the items `ordinals` of `run` on the lane of `track` again: they changed under their numbers.
    pub fn judge_again(&self, session: SessionId, (track, run): (TrackId, RunId), ordinals: Range<u64>) {
        if let Some(worker) = locked(&self.lanes).get(&(session, track)) {
            worker.judge_again(run, ordinals);
        }
    }

    /// Judges the lanes of `session` from their start again: what names their fields changed, as the DBC file of a bus.
    pub fn read_again(&self, session: SessionId) {
        locked(&self.lanes).retain(|(of, _), _| *of != session);
    }

    /// Ends the filters of `session`, whose project closed.
    pub fn forget(&self, session: SessionId) {
        self.read_again(session);
        self.wakes.wake();
    }

    /// Runs `wake` after each new result, on any thread, until the [Listening] is dropped.
    pub fn listen(&self, wake: Wake) -> Listening {
        self.wakes.listen(wake)
    }
}

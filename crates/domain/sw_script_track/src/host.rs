//! What the entries need of the app that serves them.

use crate::track::Tracks;
use std::sync::Arc;
use sw_actors::{Connection, ProjectKey};
use sw_analyses_api::ScriptedInfoOwned;
use sw_api_types::{ActorId, EntryRef, SessionTime, TrackId, TrackRef};
use sw_items::check_source::CheckSourceOwned;
use sw_lane_filter::{Fields, Source};
use sw_script_api::EntriesError;
use sw_scripts::ScriptHost;
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::{JobId, JobInfoOwned, JobStateOwned};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// What the entries need of the app that serves them.
pub trait TrackHost: ScriptHost {
    /// The entries' state of every open project.
    fn tracks(&self) -> &Tracks;

    /// The context of a call of `caller` for `project`, whichever project it shows or works in.
    fn context(self: &Arc<Self>, caller: Connection, project: ProjectKey) -> CallContext;

    /// Lets `actor` move the view of `session` as long as it is connected.
    fn let_move(&self, session: &Self::Session, actor: ActorId);

    /// Where the playhead of the view of `session` stands; `None` for a view without one.
    fn cursor(&self, session: &Self::Session) -> Option<SessionTime>;

    /// When the newest item of `track` starts; `None` for a track without one, or one that does not read.
    fn newest(&self, session: &Self::Session, track: TrackRef) -> Option<SessionTime>;

    /// Where a filter reads the tracks of `session`.
    fn filter_source(&self, session: &Arc<Self::Session>) -> Arc<dyn Source>;

    /// What the items of the lane of `track` offer a filter. It reads the store: never on a thread that serves calls.
    ///
    /// # Errors
    ///
    /// Why it takes none, in words.
    fn filter_fields(&self, session: &Arc<Self::Session>, track: TrackId) -> Result<Fields, String>;

    /// Runs `edit` as the caller of `cx`, and notes the entry it made. `refused` gives the answer to an error the commands
    /// have a variant for.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for, and a caller who is no actor.
    fn edit_entries(
        &self,
        cx: &CallContext,
        session: &Self::Session,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<EntryRef, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<EntriesError>,
    ) -> Result<EntryRef, CallError<EntriesError>>;

    /// The lanes the analysis scripts of `session` made, and its jobs.
    fn analysed(&self, session: &Self::Session) -> Analysed;

    /// Every part of the lanes that analyses of `session` compute from its recordings.
    fn computed(&self, session: &Self::Session) -> Vec<ComputedPart>;

    /// The commands as the caller of `cx`, through the gate.
    fn caller(self: &Arc<Self>, cx: &CallContext) -> sw_api::Caller;

    /// Takes that the run of `actor` entered the stretch `entry`: what it changes of the tiles is put back at its end.
    fn tour_began(&self, session: &Self::Session, entry: EntryRef, actor: ActorId);

    /// Takes that play left the stretch `entry`, and puts back what its run changed of the tiles.
    fn tour_ended(&self, session: &Self::Session, entry: EntryRef);
}

/// What the analyses of a session know of its scripts' results.
#[derive(Debug, Default)]
pub struct Analysed {
    /// Every part of every lane of an analysis script.
    pub lanes: Vec<ScriptedInfoOwned>,
    /// The session's jobs.
    pub jobs: Vec<JobInfoOwned>,
}

impl Analysed {
    pub(crate) fn job(&self, id: JobId) -> Option<&JobInfoOwned> {
        self.jobs.iter().find(|job| job.id == id)
    }

    pub(crate) fn runs(&self, id: JobId) -> bool {
        self.job(id).is_some_and(|job| job.state == JobStateOwned::Running)
    }

    /// Whether job `id` works on what is there. One that did all of it and waits for a recording to go on does not.
    pub(crate) fn works(&self, id: JobId) -> bool {
        self.job(id).is_some_and(|job| job.state == JobStateOwned::Running && job.done.get() < 1_000)
    }
}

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

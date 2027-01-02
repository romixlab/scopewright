//! What the areas need of the app that serves them.

use core::error::Error;
use core::future::Future;
use std::sync::Arc;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{SessionTime, SourceRefOwned, TrackId};
use sw_data_api::SETTING_VALUE_MAX;
use sw_data_commands::{DataHost, DataSession};
use sw_poses_api::NumberPickOwned;
use sw_reader::Decoders;
use sw_session_api::SessionError;
use sw_session_host::at_once::AtOnce;
use sw_track_reads::TrackHost;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// How many long looks into the poses of a session's robots run at once, by their kind.
#[derive(Default)]
pub struct PoseSearches {
    /// Searches of the worst difference to a ghost.
    pub(crate) worst: AtOnce,
    /// Paths of a point.
    pub(crate) traces: AtOnce,
}

/// A session whose project moves robots.
pub trait PoseSession: DataSession + TrackHost {
    /// The long looks into its robots' poses that run now.
    fn pose_searches(&self) -> &PoseSearches;

    /// Where the playhead of its view is.
    fn playhead(&self) -> Option<SessionTime>;
}

/// What the areas need of the app that serves them.
pub trait PoseHost: DataHost<Session: PoseSession> {
    /// The unit that `number` of `source` counts in, as its track in `session` tells it; empty for none. It may wait for the
    /// disk.
    fn unit_of_number(&self, session: &Self::Session, source: &SourceRefOwned, number: &NumberPickOwned) -> String;

    /// The decoders of the lanes of `session`: a track with a look is shown by it.
    fn lane_decoders(&self, session: &Self::Session) -> Decoders;

    /// Makes `edit` in the project of the caller of `cx` by one entry of theirs, which one undo takes back.
    ///
    /// # Errors
    ///
    /// When the caller is no actor or has no project, and when the project does not take the edit.
    fn edit_paths(&self, cx: &CallContext, edit: PathEditOwned) -> Result<(), CallError<SessionError>>;

    /// Refuses a track that the session of the caller of `cx` does not have.
    ///
    /// # Errors
    ///
    /// When it has none, and when its project does not read.
    fn check_track(&self, cx: &CallContext, track: TrackId) -> Result<(), CallError<SessionError>>;

    /// Has the project of the caller of `cx` keep `value` at `key`, a key of `sw_data::track_settings`; `None` takes away what
    /// it keeps. One undo takes the change back.
    ///
    /// # Errors
    ///
    /// When another edit came between, and when the project does not take it.
    fn keep_of_track(
        self: &Arc<Self>,
        cx: &CallContext,
        key: String,
        value: Option<MaxLen<String, SETTING_VALUE_MAX>>,
    ) -> impl Future<Output = Result<(), CallError<SessionError>>> + Send;

    /// The answer to a project that did not read for `why`, which the log keeps.
    fn not_read(why: &dyn Error) -> CallError<SessionError>;
}

//! What the robots and orientations need of the process and its sessions (FILE-31, TL-385), and how the app's own windows read a
//! robot.

use crate::commands::Commands;
use crate::edits::{Args, edit_in};
use crate::process::Process;
use crate::session::{lane_decoders, of_track, unit_of_number};
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{SessionTime, SourceRefOwned, TrackId};
use sw_data_api::SETTING_VALUE_MAX;
use sw_pose_commands::{PoseHost, PoseSearches, PoseSession, Posed};
use sw_poses::Answer;
use sw_poses::ghost::Ghost;
use sw_poses::moment::Moment;
use sw_poses_api::{GhostOf, NumberPickOwned, PoseErrorOwned, TraceAtOwned};
use sw_robot::{Folder, Robot};
use sw_session::ItemError;
use sw_session_api::{ChangeKind, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What a read of a robot answers.
type Reply<T> = Result<T, CallError<PoseErrorOwned>>;

impl PoseSession for Session {
    fn pose_searches(&self) -> &PoseSearches {
        &self.pose_searches
    }

    fn playhead(&self) -> Option<SessionTime> {
        self.view().get().cursors.playhead
    }
}

impl PoseHost for Process {
    fn unit_of_number(&self, session: &Session, source: &SourceRefOwned, number: &NumberPickOwned) -> String {
        unit_of_number((self, session), source, number)
    }

    fn lane_decoders(&self, session: &Session) -> sw_reader::Decoders {
        lane_decoders(self, session)
    }

    fn edit_paths(&self, cx: &CallContext, edit: PathEditOwned) -> Result<(), CallError<SessionError>> {
        let session = self.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.edit_paths(by, vec![edit]).map_err(ItemError::Store))?;
        session.note(ChangeKind::Data);
        Ok(())
    }

    fn check_track(&self, cx: &CallContext, track: TrackId) -> Result<(), CallError<SessionError>> {
        of_track::check(self, cx, track)
    }

    async fn keep_of_track(
        self: &Arc<Self>,
        cx: &CallContext,
        key: String,
        value: Option<MaxLen<String, SETTING_VALUE_MAX>>,
    ) -> Result<(), CallError<SessionError>> {
        of_track::keep(self, cx, key, value).await
    }

    fn not_read(why: &dyn core::error::Error) -> CallError<SessionError> {
        crate::project::io("read", why)
    }
}

impl Commands {
    /// Reads the pose set `name` of the shown project and its robot, off this thread. A view reads them anew when the files of
    /// the project change.
    ///
    /// # Errors
    ///
    /// There is no such pose set, or it or its robot does not read.
    pub async fn posed(&self, name: String) -> Reply<Posed> {
        sw_pose_commands::posed(self.shown(), name).await
    }

    /// Reads how the robot of `posed`, which [Self::posed] of the same project gave, stands `at` a time, off this thread. It is
    /// what `poses.pose` tells, with the place of every part.
    ///
    /// # Errors
    ///
    /// The project does not read. A track that does not is told for its joint.
    pub async fn standing(&self, posed: Arc<Posed>, at: SessionTime) -> Reply<Moment> {
        sw_pose_commands::standing(self.shown(), posed, at).await
    }

    /// Reads the pose `of` compares the robot of `posed` with `at` a time, off this thread. It is what `poses.ghost` tells, with
    /// the place of every part.
    ///
    /// # Errors
    ///
    /// The project does not read, or a recording it names holds nothing of the pose set.
    pub async fn ghosted(&self, posed: Arc<Posed>, of: GhostOf, at: SessionTime) -> Reply<Ghost> {
        sw_pose_commands::ghosted(self.shown(), posed, of, at).await
    }

    /// Reads the path of the traced point of `posed` up to `at` a time, off this thread. It is what `poses.trace` tells. A view
    /// that no longer waits for it stops it.
    ///
    /// # Errors
    ///
    /// The pose set traces no point, the path has more samples than one read takes, or the project does not read.
    pub async fn traced(&self, posed: Arc<Posed>, at: SessionTime) -> Reply<TraceAtOwned> {
        sw_pose_commands::traced(self.shown(), posed, at).await
    }

    /// Runs `work` on the robot of `posed` and the folder of the shown project that its files lie in, off this thread: to read
    /// the meshes it names.
    ///
    /// # Errors
    ///
    /// The path of the robot names no file.
    pub async fn with_robot_files<T: Send + 'static>(
        &self,
        posed: Arc<Posed>,
        work: impl FnOnce(&Robot, &dyn Folder) -> T + Send + 'static,
    ) -> Reply<T> {
        sw_pose_commands::with_robot_files(self.shown(), posed, work).await
    }

    /// Whether the shown project can take in a robot as `name`; it reads no file.
    ///
    /// # Errors
    ///
    /// No file can have that name, or a robot or a pose set has it.
    pub fn takes_robot(&self, name: &str) -> Answer<()> {
        sw_pose_commands::takes_robot(&*self.shown(), name)
    }
}

//! `poses`: the joints of a robot bound to tracks, and the pose at a time, over [sw_poses] (FILE-31).
//!
//! A pose set is a file of the project, so a change of it is an entry as any other, and an undo takes it back. Everything here may
//! wait for the disk and runs off the caller's thread.

use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, SessionTime};
use sw_capture::eventfull_store::Store;
use sw_data_commands::write_entry;
use sw_poses::kept::Kept;
use sw_poses::moment::{Moment, moment_at};
use sw_poses::robot::Reading;
use sw_poses::{Answer, kept, robot};
use sw_poses_api::{
    BaseBindingOwned, JointBindingOwned, POSE_NAME_MAX, POSE_TEXT_MAX, PartAtOwned, PoseErrorOwned, PoseMomentOwned, PoseSetOwned,
    PoseSetsOwned, ROBOT_NAME_MAX, RobotPageOwned,
};
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::IndexFrom1;
use ww_si::units::Item;

/// What a call of the area answers.
type Reply<T> = Result<T, CallError<PoseErrorOwned>>;
/// The name of a pose set.
type Name = MaxLen<String, POSE_NAME_MAX>;
/// The name of a joint or a part.
type RobotName = MaxLen<String, ROBOT_NAME_MAX>;

/// The name of the work on pose sets, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-poses";

/// The `poses` area, as [Commands](crate::Commands) serves it.
pub struct PosesArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> PosesArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Runs `work` on the session of the caller of `cx`, off this thread.
    async fn off<T: Send + 'static>(&self, cx: &CallContext, work: impl FnOnce(&Session) -> Reply<T> + Send + 'static) -> Reply<T> {
        let session = self.process.session(cx)?;
        let tasks = Arc::clone(&session.tasks);
        blocking(&*tasks, TASK, move || work(&session)).await?
    }

    /// Reads from the project of the caller of `cx`, off this thread.
    async fn read<T: Send + 'static>(&self, cx: &CallContext, work: impl FnOnce(&Store) -> Answer<T> + Send + 'static) -> Reply<T> {
        self.off(cx, move |session| work(&store_of(session)).map_err(CallError::Api)).await
    }

    /// The moment of the pose set `name` `at` a time, or at the playhead, as `told` tells it.
    async fn at<T: Send + 'static>(
        &self,
        cx: &CallContext,
        (name, at): (Name, Option<SessionTime>),
        told: impl FnOnce(&Moment, &Reading) -> Answer<T> + Send + 'static,
    ) -> Reply<T> {
        let work = move |session: &Session| {
            let playhead = || session.view().get().cursors.playhead.ok_or(CallError::Api(PoseErrorOwned::NoPlayhead));
            let at = at.map_or_else(playhead, Ok)?;
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            let moment = moment_at(session, (&set, &reading.robot), at).map_err(not_read)?;
            told(&moment, &reading).map_err(CallError::Api)
        };
        self.off(cx, work).await
    }
}

fn store_of(session: &Session) -> Arc<Store> {
    Arc::clone(session.tapes().captures().store())
}

/// The pose set `name` of `store`, and the robot it moves.
fn with_robot(store: &Store, name: &str) -> Answer<(Kept, Reading)> {
    let kept = kept::load(store, name)?;
    let reading = robot::read(store, kept.set.robot.0.as_str())?;
    Ok((kept, reading))
}

/// Why the tracks were not read. A track that does not read is told for its joint, so this is about the whole project.
fn not_read<E: core::fmt::Display>(error: CallError<E>) -> CallError<PoseErrorOwned> {
    match error {
        CallError::Common(common) => CallError::Common(common),
        CallError::Api(why) => Error::internal(why.to_string()).into(),
        _ => Error::internal("the tracks do not read".to_owned()).into(),
    }
}

impl sw_poses_api::Poses for PosesArea<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<PoseSetsOwned> {
        self.read(cx, |store| Ok(kept::list(store))).await
    }

    async fn get(&self, cx: &CallContext, name: Name) -> Reply<PoseSetOwned> {
        self.read(cx, move |store| Ok(kept::load(store, name.as_str())?.set)).await
    }

    async fn robot(&self, cx: &CallContext, name: Name, from: IndexFrom1<Item, u16>) -> Reply<RobotPageOwned> {
        let page = move |store: &Store| {
            let (kept, reading) = with_robot(store, name.as_str())?;
            Ok(robot::page(&reading, &kept.set, from))
        };
        self.read(cx, page).await
    }

    async fn make(&self, cx: &CallContext, name: Name, robot: DataPathOwned) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::make(store, by, (name.as_str(), robot)))).await
    }

    async fn use_robot(&self, cx: &CallContext, name: Name, robot: DataPathOwned) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::use_robot(store, by, (name.as_str(), robot)))).await
    }

    async fn bind(&self, cx: &CallContext, name: Name, binding: JointBindingOwned) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind(store, by, (name.as_str(), binding)))).await
    }

    async fn unbind(&self, cx: &CallContext, name: Name, joint: RobotName) -> Reply<()> {
        write_entry(
            &**self.process,
            cx,
            (TASK, move |store, by| kept::unbind(store, by, (name.as_str(), joint.as_str()))),
        )
        .await
    }

    async fn bind_base(&self, cx: &CallContext, name: Name, base: Option<BaseBindingOwned>) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind_base(store, by, (name.as_str(), base)))).await
    }

    async fn remove(&self, cx: &CallContext, name: Name) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::remove(store, by, name.as_str()))).await
    }

    async fn text(&self, cx: &CallContext, name: Name) -> Reply<MaxLen<String, POSE_TEXT_MAX>> {
        let text = self.read(cx, move |store| kept::text_of(store, name.as_str())).await?;
        // the file is read up to that length
        Ok(MaxLen::new(text).expect("at most POSE_TEXT_MAX"))
    }

    async fn write(&self, cx: &CallContext, name: Name, text: MaxLen<String, POSE_TEXT_MAX>) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::write(store, by, (name.as_str(), text.as_str())))).await
    }

    async fn pose(&self, cx: &CallContext, name: Name, at: Option<SessionTime>) -> Reply<PoseMomentOwned> {
        self.at(cx, (name, at), |moment, _| Ok(moment.told())).await
    }

    async fn part(&self, cx: &CallContext, name: Name, part: RobotName, at: Option<SessionTime>) -> Reply<PartAtOwned> {
        self.at(cx, (name, at), move |moment, reading| moment.part(&reading.robot, part.as_str())).await
    }
}

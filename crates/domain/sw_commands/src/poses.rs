//! `poses`: the joints of a robot bound to tracks, and the pose at a time, over [sw_poses] (FILE-31).
//!
//! A pose set is a file of the project, so a change of it is an entry as any other, and an undo takes it back. Everything here may
//! wait for the disk and runs off the caller's thread.

use crate::asked::Asked;
use crate::commands::Commands;
use crate::process::Process;
use crate::session::unit_of_number;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use sw_api_types::{DataPathOwned, LimitError, SessionTime, SourceRefOwned};
use sw_capture::eventfull_store::Store;
use sw_capture_api::CaptureError;
use sw_data::seen::Mark;
use sw_data_commands::write_entry;
use sw_poses::ghost::{self, Ghost, ghost_at};
use sw_poses::kept::Kept;
use sw_poses::moment::{Moment, moment_at};
use sw_poses::robot::Reading;
use sw_poses::trace::{Most, Way};
use sw_poses::worst::{self, Search};
use sw_poses::{Answer, arrows, colours, find, import, kept, meshes, robot};
use sw_poses_api::{
    ArrowBindingOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ArrowsAtOwned, BaseBindingOwned, ColourBindingOwned, ColoursAtOwned,
    GhostMomentOwned, GhostOf, JointBindingOwned, MoveFoundOwned, MoveWantedOwned, NumberPickOwned, POSE_NAME_MAX, POSE_TEXT_MAX,
    PartAtOwned, PoseErrorOwned, PoseMomentOwned, PoseRunsOwned, PoseSetOwned, PoseSetsOwned, ROBOT_NAME_MAX, RobotPageOwned,
    SetpointOwned, TRACE_ITEMS_MAX, TraceAtOwned, TraceBindingOwned, WORST_ITEMS_MAX, WorstMomentsOwned, WorstSearchOwned,
};
use sw_robot::{Folder, Robot};
use sw_session_host::host::blocking;
use sw_track_reads::{NumbersOver, numbers_over, told_by};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, IndexFrom1};

/// What a call of the area answers.
type Reply<T> = Result<T, CallError<PoseErrorOwned>>;
/// The name of a pose set.
type Name = MaxLen<String, POSE_NAME_MAX>;
/// The name of a joint or a part.
type RobotName = MaxLen<String, ROBOT_NAME_MAX>;

/// The name of the work on pose sets, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-poses";

/// Most searches for the largest error one session runs at once: each holds the samples it compares.
const WORST_SEARCHES_MAX: u8 = 2;

/// Most paths one session reads at once, those of its views among them.
const TRACES_MAX: u8 = 4;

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
        told: impl FnOnce(&PoseSetOwned, &Moment, &Reading) -> Answer<T> + Send + 'static,
    ) -> Reply<T> {
        let work = move |session: &Session| {
            let at = at_or_playhead(session, at)?;
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            let moment = moment_at(session, (&set, &reading.robot), at).map_err(not_read)?;
            told(&set, &moment, &reading).map_err(CallError::Api)
        };
        self.off(cx, work).await
    }

    /// What tells the unit of a number in the project of the caller of `cx`, empty for none. It may wait for the disk.
    fn unit_told(&self, cx: &CallContext) -> Reply<impl FnOnce(&SourceRefOwned, &NumberPickOwned) -> String + Send + 'static> {
        let (process, session) = (Arc::clone(self.process), self.process.session(cx)?);
        Ok(move |source: &SourceRefOwned, number: &NumberPickOwned| unit_of_number((&process, &session), source, number))
    }

    /// What a pose set shows beside the pose at a time, the kind that `told` tells.
    async fn beside<T: Send + 'static>(
        &self,
        cx: &CallContext,
        asked: (Name, Option<SessionTime>),
        told: fn(&PoseSetOwned, &Moment) -> T,
    ) -> Reply<T> {
        self.at(cx, asked, move |set, moment, _| Ok(told(set, moment))).await
    }
}

/// A pose set and the robot it moves, for a view in this process: no command carries the shapes of a robot.
#[derive(Debug, Clone, PartialEq)]
pub struct Posed {
    /// Which track moves which joint.
    pub set: PoseSetOwned,
    /// The robot, and what of its file is not read.
    pub reading: Reading,
    /// Which versions of its mesh files these are: another one looks different.
    pub meshes: Mark,
}

impl Commands {
    /// Reads the pose set `name` of the shown project and its robot, off this thread. A view reads them anew when the files of
    /// the project change.
    ///
    /// # Errors
    ///
    /// There is no such pose set, or it or its robot does not read.
    pub async fn posed(&self, name: String) -> Reply<Posed> {
        let session = self.shown();
        let tasks = Arc::clone(&session.tasks);
        let work = move || {
            let store = store_of(&session);
            let (Kept { set, .. }, reading) = with_robot(&store, &name).map_err(CallError::Api)?;
            let meshes = meshes::mark(&store, (set.robot.0.as_str(), &reading.robot));
            Ok(Posed { set, reading, meshes })
        };
        blocking(&*tasks, TASK, work).await?
    }

    /// Reads how the robot of `posed`, which [Self::posed] of the same project gave, stands `at` a time, off this thread. It is
    /// what `poses.pose` tells, with the place of every part.
    ///
    /// # Errors
    ///
    /// The project does not read. A track that does not is told for its joint.
    pub async fn standing(&self, posed: Arc<Posed>, at: SessionTime) -> Reply<Moment> {
        let session = self.shown();
        let tasks = Arc::clone(&session.tasks);
        let work = move || moment_at(&*session, (&posed.set, &posed.reading.robot), at).map_err(not_read);
        blocking(&*tasks, TASK, work).await?
    }

    /// Reads the pose `of` compares the robot of `posed` with `at` a time, off this thread. It is what `poses.ghost` tells, with
    /// the place of every part.
    ///
    /// # Errors
    ///
    /// The project does not read, or a recording it names holds nothing of the pose set.
    pub async fn ghosted(&self, posed: Arc<Posed>, of: GhostOf, at: SessionTime) -> Reply<Ghost> {
        let session = self.shown();
        let tasks = Arc::clone(&session.tasks);
        let work = move || ghost_at(&*session, (&posed.set, &posed.reading.robot), (of, at)).map_err(not_compared);
        blocking(&*tasks, TASK, work).await?
    }

    /// Reads the path of the traced point of `posed` up to `at` a time, off this thread. It is what `poses.trace` tells. A view
    /// that no longer waits for it stops it.
    ///
    /// # Errors
    ///
    /// The pose set traces no point, the path has more samples than one read takes, or the project does not read.
    pub async fn traced(&self, posed: Arc<Posed>, at: SessionTime) -> Reply<TraceAtOwned> {
        let session = self.shown();
        let asked = Asked::default();
        let stop = Arc::clone(&asked.stop);
        let place = session.pose_searches.traces.place(TRACES_MAX).ok_or_else(too_many_traces)?;
        let tasks = Arc::clone(&session.tasks);
        let work = move || {
            let _place = place;
            trace_of(&session, (&posed.set, &posed.reading.robot), (at, &stop))
        };
        let path = blocking(&*tasks, TASK, work).await?;
        drop(asked);
        path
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
        let session = self.shown();
        let tasks = Arc::clone(&session.tasks);
        let work = move || {
            let store = store_of(&session);
            let (folder, _) = robot::folder(&store, posed.set.robot.0.as_str()).map_err(CallError::Api)?;
            Ok(work(&posed.reading.robot, &folder))
        };
        blocking(&*tasks, TASK, work).await?
    }

    /// Whether the shown project can take in a robot as `name`; it reads no file.
    ///
    /// # Errors
    ///
    /// No file can have that name, or a robot or a pose set has it.
    pub fn takes_robot(&self, name: &str) -> Answer<()> {
        import::check_name(&store_of(&self.shown()), name)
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

/// `at`, or the time of the playhead of `session`.
fn at_or_playhead(session: &Session, at: Option<SessionTime>) -> Reply<SessionTime> {
    let playhead = || session.view().get().cursors.playhead.ok_or(CallError::Api(PoseErrorOwned::NoPlayhead));
    at.map_or_else(playhead, Ok)
}

fn too_many_traces() -> CallError<PoseErrorOwned> {
    Error::unavailable(format!("{TRACES_MAX} paths are read already: wait for one of them")).into()
}

/// The path of the point `set` traces on `robot`, up to `at` a time.
fn trace_of(session: &Session, (set, robot): (&PoseSetOwned, &Robot), (at, stop): (SessionTime, &AtomicBool)) -> Reply<TraceAtOwned> {
    let way = Way::of(set, robot).map_err(CallError::Api)?;
    way.read(session, at, Most { items_max: TRACE_ITEMS_MAX, stop })
        .map_err(|error| past(error, TRACE_ITEMS_MAX))
}

/// Why two poses were not compared: more samples than a search reads, a recording that is not there, or a project that does not
/// read.
fn not_compared(error: CallError<CaptureError>) -> CallError<PoseErrorOwned> {
    past(error, WORST_ITEMS_MAX)
}

/// Why a read of at most `items_max` samples gave nothing.
fn past(error: CallError<CaptureError>, items_max: Count<Item, u32>) -> CallError<PoseErrorOwned> {
    match error {
        CallError::Api(CaptureError::Limit { .. }) => {
            let limit = LimitError::TooMany { max: items_max.get() };
            CallError::Api(PoseErrorOwned::Limit { limit })
        }
        other => told_by(other, |lookup| PoseErrorOwned::Lookup { lookup }),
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
        let told = self.unit_told(cx)?;
        let bind = move |store: &Arc<Store>, by| {
            let unit = told(&binding.source, &binding.number);
            kept::bind(store, by, (name.as_str(), binding, &unit))
        };
        write_entry(&**self.process, cx, (TASK, bind)).await
    }

    async fn unbind(&self, cx: &CallContext, name: Name, joint: RobotName) -> Reply<()> {
        write_entry(
            &**self.process,
            cx,
            (TASK, move |store, by| kept::unbind(store, by, (name.as_str(), joint.as_str()))),
        )
        .await
    }

    async fn bind_setpoint(&self, cx: &CallContext, name: Name, setpoint: SetpointOwned) -> Reply<()> {
        let told = self.unit_told(cx)?;
        let bind = move |store: &Arc<Store>, by| {
            let unit = told(&setpoint.source, &setpoint.number);
            kept::bind_setpoint(store, by, (name.as_str(), setpoint, &unit))
        };
        write_entry(&**self.process, cx, (TASK, bind)).await
    }

    async fn unbind_setpoint(&self, cx: &CallContext, name: Name, joint: RobotName) -> Reply<()> {
        let unbind = move |store: &Arc<Store>, by| kept::unbind_setpoint(store, by, (name.as_str(), joint.as_str()));
        write_entry(&**self.process, cx, (TASK, unbind)).await
    }

    async fn bind_base(&self, cx: &CallContext, name: Name, base: Option<BaseBindingOwned>) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind_base(store, by, (name.as_str(), base)))).await
    }

    async fn bind_arrow(&self, cx: &CallContext, name: Name, arrow: ArrowBindingOwned) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind_arrow(store, by, (name.as_str(), arrow)))).await
    }

    async fn unbind_arrow(&self, cx: &CallContext, name: Name, place: ArrowPlaceOwned, shows: ArrowShows) -> Reply<()> {
        let unbind = move |store: &Arc<Store>, by| kept::unbind_arrow(store, by, (name.as_str(), (&place, shows)));
        write_entry(&**self.process, cx, (TASK, unbind)).await
    }

    async fn scale_arrows(&self, cx: &CallContext, name: Name, scale: ArrowScale) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::scale_arrows(store, by, (name.as_str(), scale)))).await
    }

    async fn bind_colour(&self, cx: &CallContext, name: Name, colour: Option<ColourBindingOwned>) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind_colour(store, by, (name.as_str(), colour)))).await
    }

    async fn bind_trace(&self, cx: &CallContext, name: Name, trace: Option<TraceBindingOwned>) -> Reply<()> {
        write_entry(&**self.process, cx, (TASK, move |store, by| kept::bind_trace(store, by, (name.as_str(), trace)))).await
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
        self.at(cx, (name, at), |_, moment, _| Ok(moment.told())).await
    }

    async fn part(&self, cx: &CallContext, name: Name, part: RobotName, at: Option<SessionTime>) -> Reply<PartAtOwned> {
        self.at(cx, (name, at), move |_, moment, reading| moment.part(&reading.robot, part.as_str())).await
    }

    async fn find(&self, cx: &CallContext, name: Name, wanted: MoveWantedOwned) -> Reply<MoveFoundOwned> {
        let work = move |session: &Session| {
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            let still = wanted.still.map(|still| numbers_over(session, still)).transpose().map_err(not_read)?;
            let moved = numbers_over(session, wanted.moved).map_err(not_read)?;
            let still = still.unwrap_or_else(NumbersOver::default);
            find::find((&set, &reading.robot), &wanted, (&moved, &still)).map_err(CallError::Api)
        };
        self.off(cx, work).await
    }
    async fn runs(&self, cx: &CallContext, name: Name) -> Reply<PoseRunsOwned> {
        let work = move |session: &Session| {
            let Kept { set, .. } = kept::load(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            ghost::runs(session, &set).map_err(not_compared)
        };
        self.off(cx, work).await
    }

    async fn ghost(&self, cx: &CallContext, name: Name, of: GhostOf, at: Option<SessionTime>) -> Reply<GhostMomentOwned> {
        let work = move |session: &Session| {
            let at = at_or_playhead(session, at)?;
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            let ghost = ghost_at(session, (&set, &reading.robot), (of, at)).map_err(not_compared)?;
            Ok(ghost.told())
        };
        self.off(cx, work).await
    }

    async fn worst(&self, cx: &CallContext, search: WorstSearchOwned) -> Reply<WorstMomentsOwned> {
        let place = self.process.session(cx)?.pose_searches.worst.place(WORST_SEARCHES_MAX);
        let place = place.ok_or_else(|| Error::unavailable("2 such searches run already: wait for one of them".to_owned()))?;
        // dropped with this call: a caller that leaves stops the search
        let asked = Asked::default();
        let stop = Arc::clone(&asked.stop);
        let work = move |session: &Session| {
            let _place = place;
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), search.name.as_str()).map_err(CallError::Api)?;
            worst::check_joints(&set, &search.joints).map_err(CallError::Api)?;
            let what = Search {
                against: search.against,
                range: search.range,
                joints: &search.joints,
                items_max: WORST_ITEMS_MAX,
                stop: &stop,
            };
            worst::worst(session, (&set, &reading.robot), &what).map_err(not_compared)
        };
        let found = self.off(cx, work).await;
        drop(asked);
        found
    }

    async fn arrows(&self, cx: &CallContext, name: Name, at: Option<SessionTime>) -> Reply<ArrowsAtOwned> {
        self.beside(cx, (name, at), arrows::told).await
    }

    async fn colours(&self, cx: &CallContext, name: Name, at: Option<SessionTime>) -> Reply<ColoursAtOwned> {
        self.beside(cx, (name, at), colours::told).await
    }

    async fn trace(&self, cx: &CallContext, name: Name, at: Option<SessionTime>) -> Reply<TraceAtOwned> {
        let place = self.process.session(cx)?.pose_searches.traces.place(TRACES_MAX).ok_or_else(too_many_traces)?;
        // dropped with this call: a caller that leaves stops the read
        let asked = Asked::default();
        let stop = Arc::clone(&asked.stop);
        let work = move |session: &Session| {
            let _place = place;
            let at = at_or_playhead(session, at)?;
            let (Kept { set, .. }, reading) = with_robot(&store_of(session), name.as_str()).map_err(CallError::Api)?;
            trace_of(session, (&set, &reading.robot), (at, &stop))
        };
        let path = self.off(cx, work).await;
        drop(asked);
        path
    }
}

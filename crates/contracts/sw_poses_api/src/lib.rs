//! Pose set commands: which track moves which joint of a robot, and the pose at a time (FILE-31).
//!
//! [PosesApi] is the `poses` area of the command API root (`sw_api`). A pose set names a robot file of the project and binds
//! joints of it to numbers of tracks. It is a text file of the project, `files/poses/NAME.kdl`, so it is saved, versioned and
//! undone as any other. A number becomes the value of its joint as `sign x number x unit / ratio + zero`.
#![cfg_attr(not(feature = "std"), no_std)]

mod binding;
mod error;
mod find;
mod ghost;
mod moment;
mod robot;
mod setpoint;
mod shown;

pub use binding::*;
pub use error::*;
pub use find::*;
pub use ghost::*;
pub use moment::*;
pub use robot::*;
pub use setpoint::*;
pub use shown::*;

#[cfg(feature = "std")]
use sw_api_types::DataPathOwned;
use sw_api_types::{DataPath, SessionTime};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, IndexFrom1};

/// Longest name of a pose set, in bytes.
pub const POSE_NAME_MAX: usize = 64;
/// Longest name of a joint or a part, in bytes.
pub const ROBOT_NAME_MAX: usize = 96;
/// Longest name of a field of an item, in bytes.
pub const POSE_FIELD_MAX: usize = 128;
/// Longest text that says why, in bytes.
pub const POSE_WHY_MAX: usize = 256;
/// Most joints one pose set binds.
pub const POSE_JOINTS_MAX: usize = 128;
/// Longest text of a pose set, in bytes.
pub const POSE_TEXT_MAX: usize = 65_536;
/// Most pose sets one answer lists.
pub const POSE_SETS_MAX: usize = 64;

/// Commands that bind the joints of a robot to tracks and read its pose.
#[ww_trait(local = "Poses")]
pub trait PosesApi {
    /// The pose sets of the project, by name.
    #[effect(read)]
    fn list() -> Result<PoseSets<'i>, PoseError<'i>>;

    /// What the pose set `name` binds.
    #[effect(read)]
    fn get(name: MaxLen<&'i str, POSE_NAME_MAX>) -> Result<PoseSet<'i>, PoseError<'i>>;

    /// The joints of the robot of the pose set `name`, from the one numbered `from` on, 1 the first: what each is, its limits
    /// and whether it is bound.
    #[effect(read)]
    fn robot(name: MaxLen<&'i str, POSE_NAME_MAX>, from: IndexFrom1<Item, u16>) -> Result<RobotPage<'i>, PoseError<'i>>;

    /// Makes a pose set that binds nothing yet, for the URDF or MJCF file `robot` of the project. Put the file and its meshes
    /// there first with `data.put_file`, in one folder such as `files/models/arm/`.
    #[effect(edit)]
    fn make(name: MaxLen<&'i str, POSE_NAME_MAX>, robot: DataPath<'i>) -> Result<(), PoseError<'i>>;

    /// Has the pose set `name` move another robot file of the project. Its bindings stay; `pose` tells of a joint the new
    /// robot does not have.
    #[effect(edit)]
    fn use_robot(name: MaxLen<&'i str, POSE_NAME_MAX>, robot: DataPath<'i>) -> Result<(), PoseError<'i>>;

    /// Binds a joint to a number of a track, in place of what it was bound to.
    #[effect(edit)]
    fn bind(name: MaxLen<&'i str, POSE_NAME_MAX>, binding: JointBinding<'i>) -> Result<(), PoseError<'i>>;

    /// Takes the binding of `joint` away, and its setpoint with it.
    #[effect(edit)]
    fn unbind(name: MaxLen<&'i str, POSE_NAME_MAX>, joint: MaxLen<&'i str, ROBOT_NAME_MAX>) -> Result<(), PoseError<'i>>;

    /// Names the track that tells where a bound joint is meant to be, in place of the one it had.
    #[effect(edit)]
    fn bind_setpoint(name: MaxLen<&'i str, POSE_NAME_MAX>, setpoint: Setpoint<'i>) -> Result<(), PoseError<'i>>;

    /// Takes the setpoint of `joint` away.
    #[effect(edit)]
    fn unbind_setpoint(name: MaxLen<&'i str, POSE_NAME_MAX>, joint: MaxLen<&'i str, ROBOT_NAME_MAX>) -> Result<(), PoseError<'i>>;

    /// Binds how the base of the robot is turned to a track of an orientation; `None` takes that away.
    #[effect(edit)]
    fn bind_base(name: MaxLen<&'i str, POSE_NAME_MAX>, base: Option<BaseBinding<'i>>) -> Result<(), PoseError<'i>>;

    /// Binds an arrow of force or torque to one to three lanes, in place of the one of that kind at that joint or part.
    #[effect(edit)]
    fn bind_arrow(name: MaxLen<&'i str, POSE_NAME_MAX>, arrow: ArrowBinding<'i>) -> Result<(), PoseError<'i>>;

    /// Takes the arrow at `place` that shows `shows` away.
    #[effect(edit)]
    fn unbind_arrow(name: MaxLen<&'i str, POSE_NAME_MAX>, place: ArrowPlace<'i>, shows: ArrowShows) -> Result<(), PoseError<'i>>;

    /// Sets how long the arrows of 1 N and of 1 N·m are drawn.
    #[effect(edit)]
    fn scale_arrows(name: MaxLen<&'i str, POSE_NAME_MAX>, scale: ArrowScale) -> Result<(), PoseError<'i>>;

    /// Colours parts by one quantity, such as the temperature of their motors, in place of the one before; `None` takes the
    /// colours away.
    #[effect(edit)]
    fn bind_colour(name: MaxLen<&'i str, POSE_NAME_MAX>, colour: Option<ColourBinding<'i>>) -> Result<(), PoseError<'i>>;

    /// Names the point of the robot whose path is drawn, and how far back; `None` takes the path away.
    #[effect(edit)]
    fn bind_trace(name: MaxLen<&'i str, POSE_NAME_MAX>, trace: Option<TraceBinding<'i>>) -> Result<(), PoseError<'i>>;

    /// Removes the pose set `name`. Its robot stays in the project.
    #[effect(edit)]
    fn remove(name: MaxLen<&'i str, POSE_NAME_MAX>) -> Result<(), PoseError<'i>>;

    /// The pose set `name` as text, in KDL.
    #[effect(read)]
    fn text(name: MaxLen<&'i str, POSE_NAME_MAX>) -> Result<MaxLen<&'i str, POSE_TEXT_MAX>, PoseError<'i>>;

    /// Makes the pose set `name` from `text`, or puts it in place of the one there. A text that does not read changes
    /// nothing.
    #[effect(edit)]
    fn write(name: MaxLen<&'i str, POSE_NAME_MAX>, text: MaxLen<&'i str, POSE_TEXT_MAX>) -> Result<(), PoseError<'i>>;

    /// The value of every bound joint and of the base `at` a time, or at the playhead without one. Each holds its own last
    /// sample at or before that time; where there is none, it says why, and is never told as 0.
    #[effect(read)]
    fn pose(name: MaxLen<&'i str, POSE_NAME_MAX>, at: Option<SessionTime>) -> Result<PoseMoment<'i>, PoseError<'i>>;

    /// Where the part `part` of the robot is `at` a time, or at the playhead without one.
    #[effect(read)]
    fn part(
        name: MaxLen<&'i str, POSE_NAME_MAX>,
        part: MaxLen<&'i str, ROBOT_NAME_MAX>,
        at: Option<SessionTime>,
    ) -> Result<PartAt<'i>, PoseError<'i>>;

    /// Finds which number moves a joint of the pose set `name`, from a move of that joint alone, there and back: its track, its
    /// direction, the ratio and the zero, and how sure that is. It reads what was recorded and moves nothing. `bind` takes a
    /// proposal as it is.
    #[effect(read)]
    fn find(name: MaxLen<&'i str, POSE_NAME_MAX>, wanted: MoveWanted<'i>) -> Result<MoveFound<'i>, PoseError<'i>>;

    /// The recordings that hold tracks of the pose set `name`, by their start: what `ghost` and `worst` take as a run.
    #[effect(read)]
    fn runs(name: MaxLen<&'i str, POSE_NAME_MAX>) -> Result<PoseRuns<'i>, PoseError<'i>>;

    /// The pose of the setpoints, or of another recording at the same time after its start, `at` a time or at the playhead, and
    /// how far each measured joint is from it.
    #[effect(read)]
    fn ghost(name: MaxLen<&'i str, POSE_NAME_MAX>, of: GhostOf, at: Option<SessionTime>) -> Result<GhostMoment<'i>, PoseError<'i>>;

    /// Searches for the moments at which a joint is furthest from its setpoint, or from another recording. It reads at most
    /// 2,000,000 samples; ask for a shorter range or fewer joints where there are more. A caller that leaves stops it.
    #[effect(read)]
    fn worst(search: WorstSearch<'i>) -> Result<WorstMoments<'i>, PoseError<'i>>;

    /// The arrows of the pose set `name` `at` a time, or at the playhead without one: each with its value, its ends and its age.
    /// One without a value says why, and is never told as 0.
    #[effect(read)]
    fn arrows(name: MaxLen<&'i str, POSE_NAME_MAX>, at: Option<SessionTime>) -> Result<ArrowsAt<'i>, PoseError<'i>>;

    /// The quantity that colours the parts `at` a time, or at the playhead without one, a number for each part.
    #[effect(read)]
    fn colours(name: MaxLen<&'i str, POSE_NAME_MAX>, at: Option<SessionTime>) -> Result<ColoursAt<'i>, PoseError<'i>>;

    /// The path of the traced point up to `at` a time, or up to the playhead without one. It has at most 1,000 points and is
    /// broken where a joint has no value. It reads at most 1,000,000 samples; bind a shorter path where there are more.
    #[effect(read)]
    fn trace(name: MaxLen<&'i str, POSE_NAME_MAX>, at: Option<SessionTime>) -> Result<TraceAt<'i>, PoseError<'i>>;
}

/// The pose sets of a project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PoseSets<'i> {
    /// Each, by name, at most [POSE_SETS_MAX].
    pub sets: MaxLen<RefVec<'i, PoseSetEntry<'i>>, POSE_SETS_MAX>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
}

/// One pose set of a project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PoseSetEntry<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, POSE_NAME_MAX>,
    /// How long its text is.
    pub size: Bytes<u64>,
}

/// A pose set.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct PoseSet<'i> {
    /// The robot file it moves, in the project.
    pub robot: DataPath<'i>,
    /// How the base is turned; `None` where nothing says so.
    pub base: Option<BaseBinding<'i>>,
    /// The bound joints, in the order of the text.
    pub joints: MaxLen<RefVec<'i, JointBinding<'i>>, POSE_JOINTS_MAX>,
    /// Where bound joints are told to go, each joint at most once.
    pub setpoints: MaxLen<RefVec<'i, Setpoint<'i>>, POSE_JOINTS_MAX>,
    /// Its arrows of force and torque, in the order of the text.
    pub arrows: MaxLen<RefVec<'i, ArrowBinding<'i>>, POSE_ARROWS_MAX>,
    /// How long they are drawn.
    pub arrow_scale: ArrowScale,
    /// What colours its parts; `None` for the colours of the robot file.
    pub colour: Option<ColourBinding<'i>>,
    /// The point whose path is drawn.
    pub trace: Option<TraceBinding<'i>>,
}

/// `Poses`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::PosesApi, local_trait = "Poses");
}
#[cfg(feature = "local")]
pub use local::{Poses, PosesDyn};

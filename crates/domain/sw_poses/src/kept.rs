//! The pose sets of a project: each a text file, `files/poses/NAME.kdl`.
//!
//! A change reads the set, changes it and writes it as one entry, which one undo takes back. It is refused where somebody else
//! changed the file in between.

use crate::robot::bytes;
use crate::{Answer, bound, moment, robot, short, shown, text};
use std::sync::Arc;
use sw_api_types::{DataPathOwned, EntryRef};
use sw_capture::Actor;
use sw_capture::eventfull_store::Store;
use sw_data::files::FileWriter;
use sw_data::names;
use sw_data::seen::{Lying, Mark};
use sw_data_api::{DataError, PathError};
use sw_poses_api::{
    ArrowBindingOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, BaseBindingOwned, ColourBindingOwned, JointBindingOwned, POSE_NAME_MAX,
    POSE_SETS_MAX, POSE_TEXT_MAX, POSE_WHY_MAX, PoseErrorOwned, PoseSetEntryOwned, PoseSetOwned, PoseSetsOwned, SetpointOwned,
    TraceBindingOwned,
};
use sw_robot::FolderError;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The folder of the pose sets in a project.
pub const FOLDER: &str = "files/poses";
/// The end of the name of the file of a pose set.
const ENDING: &str = ".kdl";
/// Most entries of the folder that a list looks at.
const LOOKED_AT_MAX: Count<Item, u32> = Count::new(4_096);

/// A pose set as it lies in the project.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// What it binds.
    pub set: PoseSetOwned,
    /// Which version of its file this is.
    mark: Mark,
}

/// The path of the pose set `name`.
///
/// # Errors
///
/// [PoseErrorOwned::BadName] for a name no file has on every PC, or one that is too long.
pub fn path_of(name: &str) -> Answer<String> {
    let refuse = |why: &str| PoseErrorOwned::BadName { why: short::<POSE_WHY_MAX>(why) };
    if name.len() > POSE_NAME_MAX {
        return Err(refuse("it is longer than 64 bytes"));
    }
    names::check(name).map_err(|error| refuse(&error.to_string()))?;
    Ok(format!("{FOLDER}/{name}{ENDING}"))
}

/// The pose sets of the project in `store`, by name.
#[must_use]
pub fn list(store: &Store) -> PoseSetsOwned {
    let page = store.paths_below(FOLDER, None, LOOKED_AT_MAX);
    let entry = |path: &String| {
        let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(ENDING)?;
        // a name another app put there, or a file in a folder below, is no pose set
        path_of(name).ok()?;
        let size = Bytes::new(sw_data::files::find(store, path).ok()?.len);
        Some(PoseSetEntryOwned { name: short(name), size })
    };
    let mut sets: Vec<_> = page.paths.iter().filter_map(entry).collect();
    let left_out = sets.len().saturating_sub(POSE_SETS_MAX);
    sets.truncate(POSE_SETS_MAX);
    PoseSetsOwned {
        sets: MaxLen::new(sets).expect("cut to its most"),
        left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
    }
}

/// Refuses a `name` that is no pose set of `store`.
///
/// # Errors
///
/// [PoseErrorOwned::NoSet] where there is none; [PoseErrorOwned::BadName] for a name no file has on every PC.
pub fn check(store: &Store, name: &str) -> Answer<()> {
    let path = path_of(name)?;
    sw_data::files::find(store, &path).map(|_| ()).map_err(|_missing| PoseErrorOwned::NoSet)
}

/// The text of the pose set `name` of `store`, as it was written. It may wait for the disk.
///
/// # Errors
///
/// [PoseErrorOwned::NoSet] where there is none; [PoseErrorOwned::NotKept] where its file does not read.
pub fn text_of(store: &Store, name: &str) -> Answer<String> {
    let bytes = bytes(store, &path_of(name)?, Bytes::new(POSE_TEXT_MAX as u64)).map_err(|error| match error {
        FolderError::Missing => PoseErrorOwned::NoSet,
        other => not_kept(&other.to_string()),
    })?;
    String::from_utf8(bytes).map_err(|error| not_kept(&format!("the file is no text: {error}")))
}

/// The pose set `name` of `store`. It may wait for the disk.
///
/// # Errors
///
/// As [text_of], and [PoseErrorOwned::BadText] for a text that is no pose set.
pub fn load(store: &Store, name: &str) -> Answer<Kept> {
    // noted before the read: a change after it is then seen
    let mark = Lying::at(store, &[&path_of(name)?]).mark;
    Ok(Kept { set: text::read(&text_of(store, name)?)?, mark })
}

/// Makes the pose set `name` for the robot file `robot` in `store`, as `by`.
///
/// # Errors
///
/// [PoseErrorOwned::Taken], [PoseErrorOwned::BadName], and [PoseErrorOwned::NoRobot] for a file that is no robot.
pub fn make(store: &Arc<Store>, by: Actor, (name, robot): (&str, DataPathOwned)) -> Answer<EntryRef> {
    let path = path_of(name)?;
    robot::read(store, robot.0.as_str())?;
    put(store, by, (&path, &text::write(&bound::empty(robot))?), None)
}

/// Has the pose set `name` of `store` move the robot file `robot`, as `by`.
///
/// # Errors
///
/// As [load] and [make].
pub fn use_robot(store: &Arc<Store>, by: Actor, (name, robot): (&str, DataPathOwned)) -> Answer<EntryRef> {
    robot::read(store, robot.0.as_str())?;
    change(store, by, name, |set| {
        set.robot = robot;
        Ok(())
    })
}

/// Binds a joint in the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// As [load] and [bound::bind]; [PoseErrorOwned::NotInRobot] for a joint the robot does not have, and
/// [PoseErrorOwned::BadBinding] for a number that is not what the joint takes. `told` is the unit that the track of the number
/// tells, empty where nobody knows one.
pub fn bind(store: &Arc<Store>, by: Actor, (name, binding, told): (&str, JointBindingOwned, &str)) -> Answer<EntryRef> {
    change(store, by, name, |set| {
        moment::check_fits(&robot::read(store, set.robot.0.as_str())?.robot, (&binding, told))?;
        bound::bind(set, binding)
    })
}

/// Takes the binding of `joint` out of the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// As [load] and [bound::unbind].
pub fn unbind(store: &Arc<Store>, by: Actor, (name, joint): (&str, &str)) -> Answer<EntryRef> {
    change(store, by, name, |set| bound::unbind(set, joint))
}

/// Names the setpoint of a joint the pose set `name` of `store` binds, as `by`.
///
/// # Errors
///
/// As [load] and [bound::bind_setpoint]; [PoseErrorOwned::BadBinding] for a number that is not what the joint takes, whose track
/// tells the unit `told` as in [bind].
pub fn bind_setpoint(store: &Arc<Store>, by: Actor, (name, setpoint, told): (&str, SetpointOwned, &str)) -> Answer<EntryRef> {
    change(store, by, name, |set| {
        let binding = bound::as_binding(set, &setpoint).ok_or(PoseErrorOwned::NotBound)?;
        moment::check_fits(&robot::read(store, set.robot.0.as_str())?.robot, (&binding, told))?;
        bound::bind_setpoint(set, setpoint)
    })
}

/// Takes the setpoint of `joint` out of the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// As [load] and [bound::unbind_setpoint].
pub fn unbind_setpoint(store: &Arc<Store>, by: Actor, (name, joint): (&str, &str)) -> Answer<EntryRef> {
    change(store, by, name, |set| bound::unbind_setpoint(set, joint))
}

/// Binds the base in the pose set `name` of `store`, or takes its binding away, as `by`.
///
/// # Errors
///
/// As [load] and [bound::bind_base].
pub fn bind_base(store: &Arc<Store>, by: Actor, (name, base): (&str, Option<BaseBindingOwned>)) -> Answer<EntryRef> {
    change(store, by, name, |set| bound::bind_base(set, base))
}

/// Binds an arrow in the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// As [load] and [shown::bind_arrow]; [PoseErrorOwned::NotInRobot] for a joint or part the robot does not have.
pub fn bind_arrow(store: &Arc<Store>, by: Actor, (name, arrow): (&str, ArrowBindingOwned)) -> Answer<EntryRef> {
    change(store, by, name, |set| {
        shown::check_arrow_fits(&robot::read(store, set.robot.0.as_str())?.robot, &arrow)?;
        shown::bind_arrow(set, arrow)
    })
}

/// Takes the arrow at a place out of the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// As [load] and [shown::unbind_arrow].
pub fn unbind_arrow(store: &Arc<Store>, by: Actor, (name, arrow): (&str, (&ArrowPlaceOwned, ArrowShows))) -> Answer<EntryRef> {
    change(store, by, name, |set| shown::unbind_arrow(set, arrow))
}

/// Sets how long the arrows of the pose set `name` of `store` are drawn, as `by`.
///
/// # Errors
///
/// As [load] and [shown::scale_arrows].
pub fn scale_arrows(store: &Arc<Store>, by: Actor, (name, scale): (&str, ArrowScale)) -> Answer<EntryRef> {
    change(store, by, name, |set| shown::scale_arrows(set, scale))
}

/// Colours the parts of the pose set `name` of `store` by one quantity, or takes the colours away, as `by`.
///
/// # Errors
///
/// As [load] and [shown::bind_colour]; [PoseErrorOwned::NotInRobot] for a part the robot does not have.
pub fn bind_colour(store: &Arc<Store>, by: Actor, (name, colour): (&str, Option<ColourBindingOwned>)) -> Answer<EntryRef> {
    change(store, by, name, |set| {
        if let Some(colour) = &colour {
            let reading = robot::read(store, set.robot.0.as_str())?;
            shown::check_parts(&reading.robot, colour.parts.iter().map(|lane| lane.part.as_str()))?;
        }
        shown::bind_colour(set, colour)
    })
}

/// Names the point of the pose set `name` of `store` whose path is drawn, or takes the path away, as `by`.
///
/// # Errors
///
/// As [load] and [shown::bind_trace]; [PoseErrorOwned::NotInRobot] for a part the robot does not have.
pub fn bind_trace(store: &Arc<Store>, by: Actor, (name, trace): (&str, Option<TraceBindingOwned>)) -> Answer<EntryRef> {
    change(store, by, name, |set| {
        if let Some(trace) = &trace {
            let reading = robot::read(store, set.robot.0.as_str())?;
            shown::check_parts(&reading.robot, core::iter::once(trace.part.as_str()))?;
        }
        shown::bind_trace(set, trace)
    })
}

/// Changes the pose set `name` of `store` by `change`, as `by`.
fn change(store: &Arc<Store>, by: Actor, name: &str, change: impl FnOnce(&mut PoseSetOwned) -> Answer<()>) -> Answer<EntryRef> {
    let Kept { mut set, mark } = load(store, name)?;
    change(&mut set)?;
    put(store, by, (&path_of(name)?, &text::write(&set)?), Some(mark))
}

/// Writes `text` as the pose set `name` of `store`, in place of the one there, as `by`. The text is kept as it is.
///
/// # Errors
///
/// [PoseErrorOwned::BadText] for a text that is no pose set; nothing is changed then.
pub fn write(store: &Arc<Store>, by: Actor, (name, text): (&str, &str)) -> Answer<EntryRef> {
    let path = path_of(name)?;
    text::read(text)?;
    let over = store.path_value(&path).map(|_| Lying::at(store, &[&path]).mark);
    put(store, by, (&path, text), over)
}

/// Removes the pose set `name` of `store`, as `by`.
///
/// # Errors
///
/// [PoseErrorOwned::NoSet] where there is none.
pub fn remove(store: &Store, by: Actor, name: &str) -> Answer<EntryRef> {
    let path = path_of(name)?;
    let mark = Lying::at(store, &[&path]).mark;
    if store.path_value(&path).is_none() {
        return Err(PoseErrorOwned::NoSet);
    }
    let gone = sw_data::edit::remove(store, by, [path.as_str()], Some(mark)).map_err(refused)?;
    gone.ok_or(PoseErrorOwned::NoSet)
}

/// Puts `text` at `path`: in the place of what `over` marks, or where nothing is.
fn put(store: &Arc<Store>, by: Actor, (path, text): (&str, &str), over: Option<Mark>) -> Answer<EntryRef> {
    let mut file = FileWriter::begin(store, path, over.is_some()).map_err(refused)?;
    file.write(text.as_bytes()).map_err(refused)?;
    file.finish(by, over).map_err(refused)
}

fn refused(error: DataError) -> PoseErrorOwned {
    match error {
        DataError::Path { why: PathError::Taken } => PoseErrorOwned::Taken,
        other => not_kept(&other.to_string()),
    }
}

fn not_kept(why: &str) -> PoseErrorOwned {
    PoseErrorOwned::NotKept { why: short::<POSE_WHY_MAX>(why) }
}

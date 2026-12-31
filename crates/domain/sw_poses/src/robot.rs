//! The robot file of a pose set, read from the project: the only files it may name are those of its own folder.

use crate::{Answer, short};
use sw_api_types::DataRoot;
use sw_capture::eventfull_store::Store;
use sw_data_api::{DataError, PathError};
use sw_poses_api::{
    JointKind, JointValue, POSE_WHY_MAX, PoseErrorOwned, PoseSetOwned, ROBOT_NOTES_MAX, ROBOT_PAGE_MAX, RobotJointOwned, RobotNoteOwned,
    RobotPageOwned,
};
pub use sw_robot::Reading;
use sw_robot::{FilePath, Folder, FolderError, Joint, Kind, Note};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, IndexFrom1};

/// The folder of the robots and meshes that were imported, each in a folder of its own.
pub const MODELS: &str = "files/models";

/// A folder of the files of a project, as a robot reads it.
pub struct ProjectFolder<'a> {
    store: &'a Store,
    /// Its path, `files/models/arm`.
    path: &'a str,
}

impl ProjectFolder<'_> {
    fn path_of(&self, file: &FilePath) -> String {
        format!("{}/{}", self.path, file.as_str())
    }
}

impl Folder for ProjectFolder<'_> {
    fn name(&self) -> Option<&str> {
        self.path.rsplit('/').next()
    }

    fn check(&self, path: &FilePath) -> Result<(), FolderError> {
        sw_data::files::find(self.store, &self.path_of(path)).map(|_| ()).map_err(not_given)
    }

    fn read(&self, path: &FilePath, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError> {
        bytes(self.store, &self.path_of(path), at_most)
    }
}

fn not_given(why: DataError) -> FolderError {
    match why {
        DataError::Path { why: PathError::NothingThere } => FolderError::Missing,
        DataError::Table { .. } => FolderError::NotAFile,
        other => FolderError::Io(std::io::Error::other(other.to_string())),
    }
}

/// The bytes of the file `path` of `store`, refused where there are more than `at_most`.
pub(crate) fn bytes(store: &Store, path: &str, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError> {
    let blob = sw_data::files::find(store, path).map_err(not_given)?;
    if blob.len > at_most.get() {
        return Err(FolderError::TooLarge { at_most });
    }
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < blob.len {
        let part = store.blob_at(&blob, Bytes::new(bytes.len() as u64));
        let part = part.map_err(|error| FolderError::Io(std::io::Error::other(error)))?;
        if part.is_empty() {
            return Err(FolderError::Io(std::io::ErrorKind::UnexpectedEof.into()));
        }
        bytes.extend(part);
    }
    Ok(bytes)
}

/// The folder a robot file may name files of, and the file in it: for one below [MODELS] its own folder there, which keeps the
/// folders of a package, and for any other the folder it lies in.
fn split(path: &str) -> Option<(&str, &str)> {
    let below = path.strip_prefix(MODELS).and_then(|rest| rest.strip_prefix('/'));
    let Some((_, file)) = below.and_then(|below| below.split_once('/')) else {
        return path.rsplit_once('/');
    };
    Some((path.strip_suffix(file)?.strip_suffix('/')?, file))
}

/// The path in the project of the file `named` by the robot file `path`; `None` for a path that can hold no robot.
pub(crate) fn beside(path: &str, named: &FilePath) -> Option<String> {
    split(path).map(|(folder, _)| format!("{folder}/{named}"))
}

/// The folder that the robot file `path` of the project in `store` may name files of, and the file in it.
///
/// # Errors
///
/// [PoseErrorOwned::NoRobot] for a path that can hold no robot.
pub fn folder<'a>(store: &'a Store, path: &'a str) -> Answer<(ProjectFolder<'a>, FilePath)> {
    if !matches!(DataRoot::split(path), Some((DataRoot::Files, _))) {
        return Err(refused("a robot is a file of the project, under files/"));
    }
    let (folder, file) = split(path).ok_or_else(|| refused("the path names no file"))?;
    let file = FilePath::new(file).map_err(|error| refused(&error.to_string()))?;
    Ok((ProjectFolder { store, path: folder }, file))
}

fn refused(why: &str) -> PoseErrorOwned {
    PoseErrorOwned::NoRobot { why: short::<POSE_WHY_MAX>(why) }
}

/// Reads the robot file `path` of the project in `store`. It may wait for the disk.
///
/// # Errors
///
/// [PoseErrorOwned::NoRobot] where there is no such file, or it is no robot.
pub fn read(store: &Store, path: &str) -> Answer<Reading> {
    let (folder, file) = folder(store, path)?;
    sw_robot::read(&folder, &file).map_err(|error| refused(&error.to_string()))
}

/// What of the file of the robot `reading` is not read, a line for each place.
#[must_use]
pub fn not_read(reading: &Reading) -> Vec<String> {
    let more = reading.notes.left_out.get();
    let more = (more > 0).then(|| format!("the robot file has {more} more such places, which are not kept"));
    reading.notes.list.iter().map(told).chain(more).collect()
}

/// What of a robot file is not read, in words.
fn told(note: &Note) -> String {
    format!("{}, line {}: {}", note.file, note.line, note.what)
}

/// The joints of the robot `reading` from the one numbered `from` on, with those `set` binds marked.
#[must_use]
pub fn page(reading: &Reading, set: &PoseSetOwned, from: IndexFrom1<Item, u16>) -> RobotPageOwned {
    let robot = &reading.robot;
    let rows = (from.get()..).zip(robot.joints().iter().skip(usize::from(from.get()).saturating_sub(1)));
    let numbered = rows.filter_map(|(number, joint)| Some((IndexFrom1::try_new(number).ok()?, joint)));
    let joints: Vec<_> = numbered.clone().take(ROBOT_PAGE_MAX).map(|(number, joint)| joint_of(set, number, joint)).collect();
    let next = numbered.clone().nth(ROBOT_PAGE_MAX).map(|(number, _)| number);
    let notes = reading.notes.list.iter().take(ROBOT_NOTES_MAX);
    let notes = notes.map(|note| RobotNoteOwned { text: short(&told(note)) });
    RobotPageOwned {
        name: short(robot.name().unwrap_or_default()),
        parts: Count::new(u16::try_from(robot.parts().len()).unwrap_or(u16::MAX)),
        joints: MaxLen::new(joints).expect("at most a page"),
        next,
        notes: MaxLen::new(notes.collect()).expect("at most ROBOT_NOTES_MAX"),
    }
}

fn joint_of(set: &PoseSetOwned, number: IndexFrom1<Item, u16>, joint: &Joint) -> RobotJointOwned {
    let name = joint.name.as_deref().unwrap_or_default();
    let (kind, limits) = match joint.kind {
        Kind::Fixed => (JointKind::Fixed, None),
        Kind::Turning { range, .. } => (JointKind::Turning, Some((JointValue::Angle(range.from), JointValue::Angle(range.to)))),
        Kind::Continuous { .. } => (JointKind::Turning, None),
        Kind::Sliding { range, .. } => (
            JointKind::Sliding,
            range.map(|range| (JointValue::Length(range.from), JointValue::Length(range.to))),
        ),
        Kind::Ball { .. } | Kind::Free => (JointKind::Several, None),
    };
    RobotJointOwned {
        number,
        name: short(name),
        kind,
        least: limits.map(|(least, _)| least),
        most: limits.map(|(_, most)| most),
        is_bound: set.joints.iter().any(|bound| bound.joint.as_str() == name),
        follows: joint.follows.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_imported_robot_has_its_whole_folder() {
        for (path, wanted) in [
            ("files/models/arm/urdf/arm.urdf", ("files/models/arm", "urdf/arm.urdf")),
            ("files/models/arm/arm.urdf", ("files/models/arm", "arm.urdf")),
            ("files/bench/arm/arm.urdf", ("files/bench/arm", "arm.urdf")),
            ("files/models/arm.urdf", ("files/models", "arm.urdf")),
        ] {
            assert_eq!(split(path), Some(wanted), "{path}");
        }
    }
}

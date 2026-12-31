//! From a file in a folder to a robot.

use crate::error::{RobotError, Why};
use crate::file_path::FilePath;
use crate::folder::Folder;
use crate::mjcf::{self, Sources};
use crate::notes::Notes;
use crate::sdf;
use crate::tree::Robot;
use crate::urdf;
use crate::xml::{self, El};

/// A robot as a file has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The robot.
    pub robot: Robot,
    /// What of the file is not in the robot, for the person to see.
    pub notes: Notes,
}

/// Reads the robot in `file` of `folder`: a URDF file, or an MJCF or SDF file with those it includes.
///
/// Of several models in an SDF file it reads the first, and names the others in the notes. [`read_model`] takes another.
///
/// Meshes are looked for in `folder` and nowhere else, and are not opened.
///
/// # Errors
///
/// A file that is no robot, a limit passed, a number no robot has, parts that make no tree, and a path that leads out
/// of the folder. See [Why].
pub fn read(folder: &dyn Folder, file: &FilePath) -> Result<Reading, RobotError> {
    reading((folder, file), None)
}

/// Reads the robot called `model` in `file` of `folder`, as [read] does.
///
/// # Errors
///
/// Those of [read], and a file without a robot of this name.
pub fn read_model(folder: &dyn Folder, file: &FilePath, model: &str) -> Result<Reading, RobotError> {
    reading((folder, file), Some(model))
}

fn reading((folder, file): (&dyn Folder, &FilePath), model: Option<&str>) -> Result<Reading, RobotError> {
    let text = xml::text(folder, file)?;
    let mut notes = Notes::default();
    let robot = robot((folder, file), &text, model, &mut notes)?;
    notes.in_order();
    Ok(Reading { robot, notes })
}

fn robot((folder, file): (&dyn Folder, &FilePath), text: &str, model: Option<&str>, notes: &mut Notes) -> Result<Robot, RobotError> {
    let document = xml::parse(file, text).map_err(|error| match error.why {
        Why::Xml(why) if urdf::is_xacro(&why) => RobotError { why: Why::Xacro, ..error },
        why => RobotError { why, ..error },
    })?;
    let root = El::root(&document, file);
    let robot = match root.tag() {
        "robot" => urdf::read(root, folder, notes),
        "mujoco" => mjcf(folder, root, text, notes),
        "sdf" => return sdf(folder, root, (text, model), notes),
        _ => Err(root.refuse(Why::NotARobot)),
    }?;
    // these files have one robot, so another name is not in there
    match model {
        Some(model) if robot.name() != Some(model) => Err(root.bad("the name of the robot in this file", model)),
        _ => Ok(robot),
    }
}

/// The robot called `model`, or the first, in an SDF file with these contents.
fn sdf(folder: &dyn Folder, root: El<'_>, (text, model): (&str, Option<&str>), notes: &mut Notes) -> Result<Robot, RobotError> {
    let files = sdf::Files::gather(folder, root.file(), text, model)?;
    let documents = files.parse()?;
    let sources = sdf::Sources::new(&files, &documents).ok_or_else(|| root.refuse(Why::NotARobot))?;
    sdf::read(&sources, folder, model, notes)
}

/// The robot in an MJCF file with these contents.
fn mjcf(folder: &dyn Folder, root: El<'_>, text: &str, notes: &mut Notes) -> Result<Robot, RobotError> {
    let texts = mjcf::gather(folder, root.file(), text)?;
    let files = texts.parse()?;
    // the main file is always there
    let sources = Sources::new(&files).ok_or_else(|| root.refuse(Why::NotARobot))?;
    mjcf::read(&sources, folder, notes)
}

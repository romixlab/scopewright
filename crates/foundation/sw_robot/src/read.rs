//! From a file in a folder to a robot.

use crate::error::{RobotError, Why};
use crate::file_path::FilePath;
use crate::folder::Folder;
use crate::mjcf::{self, Sources, Texts};
use crate::notes::Notes;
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

/// Reads the robot in `file` of `folder`: a URDF file, or an MJCF file with those it includes.
///
/// Meshes are looked for in `folder` and nowhere else, and are not opened.
///
/// # Errors
///
/// A file that is no robot, a limit passed, a number no robot has, parts that make no tree, and a path that leads out
/// of the folder. See [Why].
pub fn read(folder: &dyn Folder, file: &FilePath) -> Result<Reading, RobotError> {
    let text = xml::text(folder, file)?;
    let mut notes = Notes::default();
    let robot = robot(folder, file, &text, &mut notes)?;
    notes.in_order();
    Ok(Reading { robot, notes })
}

fn robot(folder: &dyn Folder, file: &FilePath, text: &str, notes: &mut Notes) -> Result<Robot, RobotError> {
    let document = xml::parse(file, text).map_err(|error| match error.why {
        Why::Xml(why) if urdf::is_xacro(&why) => RobotError { why: Why::Xacro, ..error },
        why => RobotError { why, ..error },
    })?;
    let root = El::root(&document, file);
    match root.tag() {
        "robot" => urdf::read(root, folder, notes),
        "mujoco" => mjcf(folder, root, text, notes),
        _ => Err(root.refuse(Why::NotARobot)),
    }
}

/// The robot in an MJCF file with these contents.
fn mjcf(folder: &dyn Folder, root: El<'_>, text: &str, notes: &mut Notes) -> Result<Robot, RobotError> {
    let texts = Texts::gather(folder, root.file(), text.to_owned())?;
    let files = texts.parse()?;
    // the main file is always there
    let sources = Sources::new(&files).ok_or_else(|| root.refuse(Why::NotARobot))?;
    mjcf::read(&sources, folder, notes)
}

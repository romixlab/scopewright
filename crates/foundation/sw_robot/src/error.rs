//! Why a robot cannot be read.

use crate::build::TreeError;
use crate::file_path::{FilePath, PathError, told};
use crate::folder::FolderError;
use std::fmt;

/// Why a robot cannot be read, and where.
#[derive(Debug)]
pub struct RobotError {
    /// The file it is in.
    pub file: FilePath,
    /// The line of it, counted from 1; `None` where it is about the whole file.
    pub line: Option<u32>,
    /// What is wrong there.
    pub why: Why,
}

/// What is wrong with a robot file.
#[derive(Debug)]
#[non_exhaustive]
pub enum Why {
    /// The folder does not give the file.
    Folder(FolderError),
    /// It names a file that a robot must not name.
    Path(PathError),
    /// A file that it names is not given by the folder.
    Named {
        /// The file.
        path: FilePath,
        /// Why not.
        why: FolderError,
    },
    /// It is not in UTF-8.
    NotText(std::str::Utf8Error),
    /// It is no XML.
    Xml(roxmltree::Error),
    /// More of something than a robot file may have.
    TooMany {
        /// What there is too much of.
        what: &'static str,
        /// The most there may be.
        most: u32,
    },
    /// It is XML of another kind.
    NotARobot,
    /// It holds expressions of xacro, which would have to be run.
    Xacro,
    /// It needs something that is not read, and without which the robot would be another one.
    Needs {
        /// What.
        what: String,
    },
    /// Something is missing.
    Missing {
        /// What.
        what: &'static str,
    },
    /// Something has a value that it cannot have.
    Bad {
        /// What.
        what: &'static str,
        /// The value, cut short where it is long.
        value: String,
    },
    /// The parts and joints make no tree.
    Tree(TreeError),
}

impl fmt::Display for RobotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(line) = self.line {
            write!(f, ", line {line}")?;
        }
        write!(f, ": {}", self.why)
    }
}

impl std::error::Error for RobotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.why {
            Why::Folder(why) | Why::Named { why, .. } => Some(why),
            Why::Path(why) => Some(why),
            Why::NotText(why) => Some(why),
            Why::Xml(why) => Some(why),
            Why::Tree(why) => Some(why),
            _ => None,
        }
    }
}

impl Why {
    /// The error it comes from, where that says it all.
    fn cause(&self) -> Option<&dyn fmt::Display> {
        match self {
            Self::Folder(why) => Some(why),
            Self::Path(why) => Some(why),
            Self::Tree(why) => Some(why),
            _ => None,
        }
    }
}

impl Why {
    /// What to say where there is nothing to fill in.
    const fn plain(&self) -> Option<&'static str> {
        match self {
            Self::NotText(_) => Some("it is no text in UTF-8"),
            Self::NotARobot => Some("it is no robot: URDF starts with <robot>, MJCF with <mujoco>, and SDF with <sdf>"),
            Self::Xacro => Some(
                "it holds expressions of xacro, which are not run here; expand it with xacro first, \
                 as in \"xacro robot.urdf.xacro > robot.urdf\", and open the result",
            ),
            _ => None,
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(cause) = self.cause() {
            return write!(f, "{cause}");
        }
        match self {
            Self::Named { path, why } => write!(f, "the file {} is not read: {why}", told(path.as_str())),
            Self::Xml(why) => write!(f, "it is no XML that can be read: {why}"),
            Self::TooMany { what, most } => write!(f, "it has more than {most} {what}"),
            Self::Needs { what } => write!(f, "it needs {what}, which is not read, and the robot would be another one without it"),
            Self::Missing { what } => write!(f, "{what} is missing"),
            Self::Bad { what, value } => write!(f, "{what} cannot be {value:?}"),
            // the others are told by [Self::cause], or are plain
            _ => f.write_str(self.plain().unwrap_or_default()),
        }
    }
}

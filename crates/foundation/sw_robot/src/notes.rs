//! What a file holds and is not read, for the person to see.

use crate::file_path::FilePath;
use crate::xml::El;
use exact_units::Count;
use exact_units::units::Item;
use std::fmt;

/// The most different things that are told; the rest is counted.
const NOTES_MAX: usize = 64;

/// What was not read of a file, or not as it stands there.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Notes {
    /// Each thing once, by file and line.
    pub list: Vec<Note>,
    /// How many more there were after the list was full.
    pub left_out: Count<Item, u32>,
}

/// One thing that was not read, or not as it stands in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What.
    pub what: What,
    /// The file it is first in.
    pub file: FilePath,
    /// The line it is first in, counted from 1.
    pub line: u32,
    /// How often it is there.
    pub times: Count<Item, u32>,
}

/// What a note is about.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum What {
    /// An element that is not read, with all in it.
    Element {
        /// Its name.
        name: String,
    },
    /// A mesh whose file is not in the folder; the shape is left out.
    NoMesh {
        /// The path as the file has it.
        path: String,
    },
    /// The limits of a joint are missing or the wrong way round; it has none here.
    NoLimits {
        /// The joint.
        joint: String,
    },
    /// A mesh is turned and scaled differently along its axes; the shape is left out.
    Skewed {
        /// The path of its file.
        path: String,
    },
    /// Two parts that hold each other: the robot has a closed loop, which stays open here.
    OpenLoop,
    /// A setting, or a shape, that is not used; places may differ from those of the program the file is for.
    Setting {
        /// What it is.
        name: &'static str,
    },
    /// Another model of the file; only one is read.
    Model {
        /// Its name.
        name: String,
    },
    /// The joint moves in a plane only; here it is free.
    Planar {
        /// The joint.
        joint: String,
    },
}

impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Element { name } => write!(f, "<{name}> is not read"),
            Self::NoMesh { path } => write!(f, "the mesh {path} is not in the folder; its shape is left out"),
            Self::NoLimits { joint } => write!(f, "the joint {joint} has no usable limits; it is shown without any"),
            Self::Skewed { path } => write!(f, "the mesh {path} is turned and scaled unevenly; its shape is left out"),
            Self::OpenLoop => f.write_str("parts hold each other in a closed loop, which is shown open"),
            Self::Setting { name } => write!(f, "{name} is not used"),
            Self::Model { name } => write!(f, "the model {name} is not read; the file has several, and one is read"),
            Self::Planar { joint } => write!(f, "the joint {joint} moves in a plane; it is read as a free joint"),
        }
    }
}

impl Notes {
    /// Tells `what`, met at `at`; once more where it is told already.
    pub(crate) fn tell(&mut self, what: What, at: El<'_>) {
        let one = Count::new(1);
        if let Some(note) = self.list.iter_mut().find(|note| note.what == what) {
            note.times += one;
        } else if self.list.len() < NOTES_MAX {
            self.list.push(Note { what, file: at.file().clone(), line: at.line(), times: one });
        } else {
            self.left_out += one;
        }
    }

    /// Sorts them by file and line: a reader does not go through a file from top to bottom.
    pub(crate) fn in_order(&mut self) {
        self.list.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    }

    /// Tells that the element is not read.
    pub(crate) fn unread(&mut self, at: El<'_>) {
        self.tell(What::Element { name: crate::file_path::told(at.tag()) }, at);
    }
}

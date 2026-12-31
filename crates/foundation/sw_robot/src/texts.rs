//! The files of one robot: the main one and those that they name.

use crate::error::{RobotError, Why};
use crate::file_path::FilePath;
use crate::folder::Folder;
use crate::xml::{self, El, FILE_LEN_MAX};
use exact_units::Bytes;
use roxmltree::Document;

/// The most files of one robot.
pub(crate) const FILES_MAX: u32 = 64;

/// The files of a robot, read; the main one is the first.
pub(crate) struct Texts {
    files: Vec<(FilePath, String)>,
}

impl Texts {
    pub(crate) fn new(main: FilePath, text: String) -> Self {
        Self { files: vec![(main, text)] }
    }

    /// One of the files, in the order they were added.
    pub(crate) fn get(&self, number: usize) -> Option<(&FilePath, &str)> {
        self.files.get(number).map(|(file, text)| (file, text.as_str()))
    }

    pub(crate) fn has(&self, path: &FilePath) -> bool {
        self.files.iter().any(|(there, _)| there == path)
    }

    /// Reads the file at `path`, which the element `at` names `name`.
    pub(crate) fn add(&mut self, at: El<'_>, name: &str, path: FilePath, folder: &dyn Folder) -> Result<(), RobotError> {
        if self.files.len() >= FILES_MAX as usize {
            return Err(at.refuse(Why::TooMany { what: "files", most: FILES_MAX }));
        }
        let text = xml::text(folder, &path).map_err(|error| match error.why {
            Why::Folder(why) => at.refuse(Why::Named { path: path.clone(), why }),
            why => RobotError { why, ..error },
        })?;
        let all: u64 = self.files.iter().map(|(_, text)| text).chain([&text]).map(|text| text.len() as u64).sum();
        if Bytes::new(all) > FILE_LEN_MAX {
            return Err(at.bad("a file that makes the robot too large", name));
        }
        self.files.push((path, text));
        Ok(())
    }

    /// The files as XML.
    pub(crate) fn parse(&self) -> Result<Vec<(&FilePath, Document<'_>)>, RobotError> {
        self.files.iter().map(|(file, text)| Ok((file, xml::parse(file, text)?))).collect()
    }
}

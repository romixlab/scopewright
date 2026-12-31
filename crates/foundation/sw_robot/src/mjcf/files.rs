//! The main file and those it includes.

use crate::error::{RobotError, Why};
use crate::file_path::FilePath;
use crate::folder::Folder;
use crate::xml::{self, El, FILE_LEN_MAX};
use exact_units::Bytes;
use roxmltree::Document;
use std::collections::HashMap;

/// The most files of one robot.
const FILES_MAX: u32 = 64;

/// The files of a robot, read; the main one is the first.
pub(crate) struct Texts {
    files: Vec<(FilePath, String)>,
}

impl Texts {
    /// The main file, and every file that one of them includes. Each may be included once, so no ring can form.
    pub(crate) fn gather(folder: &dyn Folder, main: &FilePath, text: String) -> Result<Self, RobotError> {
        let mut all = Self { files: vec![(main.clone(), text)] };
        let mut read = 0;
        while let Some((file, text)) = all.files.get(read) {
            let mut new = Vec::new();
            for include in El::root(&xml::parse(file, text)?, file).all().filter(|element| element.tag() == "include") {
                new.push(all.included(include, &new, folder)?);
            }
            all.files.append(&mut new);
            read += 1;
        }
        Ok(all)
    }

    /// The file that an element includes, where `new` are to be added to those here.
    ///
    /// It is looked for beside the main file, also when a file that lies elsewhere includes it, as `MuJoCo` does.
    fn included(&self, include: El<'_>, new: &[(FilePath, String)], folder: &dyn Folder) -> Result<(FilePath, String), RobotError> {
        let there = || self.files.iter().chain(new);
        let name = include.needed("file")?;
        let main = self.files.first().map_or_else(|| include.file(), |(main, _)| main);
        let path = include.beside(main, name)?;
        if there().any(|(there, _)| *there == path) {
            return Err(include.bad("the name of a file included twice", name));
        }
        if there().count() >= FILES_MAX as usize {
            return Err(include.refuse(Why::TooMany { what: "files", most: FILES_MAX }));
        }
        let text = xml::text(folder, &path).map_err(|error| match error.why {
            Why::Folder(why) => include.refuse(Why::Named { path: path.clone(), why }),
            why => RobotError { why, ..error },
        })?;
        let all: u64 = there().map(|(_, text)| text).chain([&text]).map(|text| text.len() as u64).sum();
        if Bytes::new(all) > FILE_LEN_MAX {
            return Err(include.bad("a file that makes the robot too large", name));
        }
        Ok((path, text))
    }

    /// The files as XML.
    pub(crate) fn parse(&self) -> Result<Vec<(&FilePath, Document<'_>)>, RobotError> {
        self.files.iter().map(|(file, text)| Ok((file, xml::parse(file, text)?))).collect()
    }
}

/// The files of a robot as one.
pub(crate) struct Sources<'a> {
    main: El<'a>,
    roots: HashMap<&'a FilePath, El<'a>>,
}

impl<'a> Sources<'a> {
    /// The parsed files as one; `None` where there are none.
    pub(crate) fn new(files: &'a [(&'a FilePath, Document<'a>)]) -> Option<Self> {
        let roots = files.iter().map(|(file, document)| (*file, El::root(document, file)));
        let main = roots.clone().next()?.1;
        Some(Self { main, roots: roots.collect() })
    }

    /// The outermost element of the main file.
    pub(super) const fn root(&self) -> El<'a> {
        self.main
    }

    /// The elements one level down, with those of an included file in the place of its `<include>`.
    pub(super) fn children(&self, element: El<'a>) -> Vec<El<'a>> {
        let mut children = Vec::new();
        // each file is included once, so this ends
        let mut left: Vec<_> = vec![element.children()];
        while let Some(last) = left.last_mut() {
            let Some(child) = last.next() else {
                left.pop();
                continue;
            };
            if child.tag() == "include" {
                left.extend(self.included(child).map(El::children));
            } else {
                children.push(child);
            }
        }
        children
    }

    fn included(&self, include: El<'a>) -> Option<El<'a>> {
        let path = include.beside(self.main.file(), include.attribute("file")?).ok()?;
        self.roots.get(&path).copied()
    }
}

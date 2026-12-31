//! The main file and those it includes.

use crate::error::RobotError;
use crate::file_path::FilePath;
use crate::folder::Folder;
use crate::texts::Texts;
use crate::xml::{self, El};
use roxmltree::Document;
use std::collections::HashMap;

/// Reads the main file, and every file that one of them includes. Each may be included once, so no ring can form.
///
/// A file is looked for beside the main one, also when a file that lies elsewhere includes it, as `MuJoCo` does.
pub(crate) fn gather(folder: &dyn Folder, main: &FilePath, text: &str) -> Result<Texts, RobotError> {
    let mut all = Texts::new(main.clone(), text.to_owned());
    let mut read = 0;
    while let Some((file, text)) = all.get(read) {
        // the document borrows its text, and the list of files grows
        let (file, text) = (file.clone(), text.to_owned());
        for include in El::root(&xml::parse(&file, &text)?, &file).all().filter(|element| element.tag() == "include") {
            let name = include.needed("file")?;
            let path = include.beside(main, name)?;
            if all.has(&path) {
                return Err(include.bad("the name of a file included twice", name));
            }
            all.add(include, name, path, folder)?;
        }
        read += 1;
    }
    Ok(all)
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

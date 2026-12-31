//! The main file and the models it includes, all out of one folder.

use super::choice::choose;
use super::pose::filled;
use crate::error::{RobotError, Why};
use crate::file_path::{FilePath, told};
use crate::folder::{Folder, FolderError};
use crate::package::places;
use crate::texts::{FILES_MAX, Texts};
use crate::xml::{self, El};
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use roxmltree::Document;
use std::collections::HashMap;

/// The most bytes of a `model.config`: some lines about the model.
const CONFIG_LEN_MAX: Bytes<u64> = Bytes::new(1 << 16);
/// The first and the last version of SDF that is read, both 1.x. Before the first a pose had another name.
const VERSIONS: [u32; 2] = [4, 12];

/// The x of a version 1.x of SDF.
pub(super) type Version = Count<Item, u32>;

/// The version in the attribute of an element; `None` where it is not read here.
fn version(text: &str) -> Option<Version> {
    let [first, last] = VERSIONS;
    let minor = text.trim().strip_prefix("1.")?.parse().ok()?;
    (first..=last).contains(&minor).then(|| Count::new(minor))
}

/// The version of the file the element is in.
pub(super) fn version_of(element: El<'_>) -> Result<Version, RobotError> {
    let root = element.outermost();
    let text = root.needed("version")?;
    version(text).ok_or_else(|| root.bad("a version of SDF from 1.4 to 1.12", text))
}

/// The files of a robot, read.
pub(crate) struct Files {
    texts: Texts,
    /// The file that stands for a model, by the text of its `<uri>`.
    uris: HashMap<String, FilePath>,
}

impl Files {
    /// Reads the main file and those that the robot called `model`, or the first, includes. Others are not looked for.
    pub(crate) fn gather(folder: &dyn Folder, main: &FilePath, text: &str, model: Option<&str>) -> Result<Self, RobotError> {
        let mut all = Self {
            texts: Texts::new(main.clone(), text.to_owned()),
            uris: HashMap::new(),
        };
        let mut read = 0;
        while let Some((file, text)) = all.texts.get(read) {
            // the document borrows its text, and the list of files grows
            let (file, text) = (file.clone(), text.to_owned());
            let document = xml::parse(&file, &text)?;
            let root = El::root(&document, &file);
            if let Some(element) = root.all().find(|element| element.is_xacro()) {
                return Err(element.refuse(Why::Xacro));
            }
            let top = if read == 0 { choose(root, model)?.model } else { model_in(root)? };
            for include in includes(top) {
                all.include(include, folder)?;
            }
            read += 1;
        }
        Ok(all)
    }

    /// Finds the file of an `<include>`, and reads it where that is not done yet.
    fn include(&mut self, include: El<'_>, folder: &dyn Folder) -> Result<(), RobotError> {
        let uri = include.needs_said("uri")?;
        if self.uris.contains_key(uri) {
            return Ok(());
        }
        // two names may lead to one file, so the files alone do not bound the names
        if self.uris.len() >= FILES_MAX as usize {
            return Err(include.refuse(Why::TooMany { what: "files", most: FILES_MAX }));
        }
        let path = file_of(include, uri, folder)?;
        if !self.texts.has(&path) {
            self.texts.add(include, uri, path.clone(), folder)?;
        }
        self.uris.insert(uri.to_owned(), path);
        Ok(())
    }

    /// The files as XML.
    pub(crate) fn parse(&self) -> Result<Vec<(&FilePath, Document<'_>)>, RobotError> {
        self.texts.parse()
    }
}

/// The parsed files of a robot.
pub(crate) struct Sources<'a> {
    main: El<'a>,
    roots: HashMap<&'a FilePath, El<'a>>,
    uris: &'a HashMap<String, FilePath>,
}

impl<'a> Sources<'a> {
    /// The parsed files with the names they are included by; `None` where there are none.
    pub(crate) fn new(files: &'a Files, documents: &'a [(&'a FilePath, Document<'a>)]) -> Option<Self> {
        let roots = documents.iter().map(|(file, document)| (*file, El::root(document, file)));
        let main = roots.clone().next()?.1;
        Some(Self { main, roots: roots.collect(), uris: &files.uris })
    }

    /// The outermost element of the main file.
    pub(super) const fn main(&self) -> El<'a> {
        self.main
    }

    /// The model that an `<include>` stands for.
    pub(super) fn included(&self, include: El<'a>) -> Result<El<'a>, RobotError> {
        let uri = include.needs_said("uri")?;
        let root = self.uris.get(uri).and_then(|path| self.roots.get(path));
        model_in(*root.ok_or_else(|| include.bad("uri", uri))?)
    }
}

/// The one model of a file that is included.
fn model_in(root: El<'_>) -> Result<El<'_>, RobotError> {
    if root.tag() != "sdf" {
        return Err(root.refuse(Why::NotARobot));
    }
    root.child("model").ok_or_else(|| root.refuse(Why::Missing { what: "model" }))
}

/// Every `<include>` of a model and of the models in it, or the element itself where it is one.
fn includes(top: El<'_>) -> Vec<El<'_>> {
    let mut left = vec![top];
    let mut includes = Vec::new();
    while let Some(element) = left.pop() {
        match element.tag() {
            "include" => includes.push(element),
            _ => left.extend(element.children().filter(|child| matches!(child.tag(), "model" | "include"))),
        }
    }
    includes
}

/// The file that the `uri` of an `<include>` stands for: of a model in the folder, or of the model that is the folder.
fn file_of(include: El<'_>, uri: &str, folder: &dyn Folder) -> Result<FilePath, RobotError> {
    let Some(inside) = uri.strip_prefix("model://") else {
        let what = format!("the model {:?} from outside its folder", told(uri));
        return Err(include.refuse(Why::Needs { what }));
    };
    let model = include.path(inside)?;
    if model.last().ends_with(".sdf") {
        let places = places(include, "uri", uri, folder)?;
        return first_there(include, places, folder)?.ok_or_else(|| missing(include, model));
    }
    let (first, rest) = model.as_str().split_once('/').unwrap_or((model.as_str(), "."));
    // only a folder of that name is taken for the model: it holds the main file, which would include itself
    let own = (folder.name() == Some(first)).then_some(rest);
    for at in own.into_iter().chain([model.as_str()]) {
        if let Some(file) = in_model(include, at, folder)? {
            return Ok(file);
        }
    }
    let path = include.path(&format!("{model}/model.sdf"))?;
    Err(missing(include, path))
}

fn missing(include: El<'_>, path: FilePath) -> RobotError {
    include.refuse(Why::Named { path, why: FolderError::Missing })
}

/// The file of the model in the folder `at`: what its `model.config` names, or else `model.sdf`.
fn in_model(include: El<'_>, at: &str, folder: &dyn Folder) -> Result<Option<FilePath>, RobotError> {
    let config = include.path(&format!("{at}/model.config"))?;
    if is_there(include, &config, folder)? {
        return by_config(&config, folder).map(Some);
    }
    let plain = include.path(&format!("{at}/model.sdf"))?;
    first_there(include, vec![plain], folder)
}

/// The first of these files that the folder has.
fn first_there(include: El<'_>, paths: Vec<FilePath>, folder: &dyn Folder) -> Result<Option<FilePath>, RobotError> {
    for path in paths {
        if is_there(include, &path, folder)? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Whether the folder has the file; one that it must not give is refused.
fn is_there(include: El<'_>, path: &FilePath, folder: &dyn Folder) -> Result<bool, RobotError> {
    match folder.check(path) {
        Ok(()) => Ok(true),
        Err(FolderError::Missing) => Ok(false),
        Err(why) => Err(include.refuse(Why::Named { path: path.clone(), why })),
    }
}

/// The file that a `model.config` names for the latest version that is read here.
fn by_config(config: &FilePath, folder: &dyn Folder) -> Result<FilePath, RobotError> {
    let text = xml::text_within(folder, config, CONFIG_LEN_MAX)?;
    let document = xml::parse(config, &text)?;
    let root = El::root(&document, config);
    let [first, _] = VERSIONS;
    let named = root.children().filter(|element| element.tag() == "sdf").filter_map(|element| {
        // one that says no version may have any
        let version = filled(element, "version").map_or(Some(Count::new(first)), version)?;
        Some((version, element))
    });
    let (_, element) = named.max_by_key(|(version, _)| *version).ok_or_else(|| root.refuse(Why::Missing { what: "sdf" }))?;
    let name = element.text()?;
    element.beside(config, name)
}

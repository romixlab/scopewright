//! The record of what the app made in the folders of agents. It lies in the install's folder and is written before
//! anything is made, so nothing of the app's is ever without a line in it.

use crate::SkillError;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

/// The record's file in the install's folder.
pub const RECORD_FILE: &str = "skill.toml";
/// Held while the record and what it names change.
const LOCK_FILE: &str = "skill.lock";
/// The record as it is written, before it takes the place of the old one.
const NEW_FILE: &str = "skill.toml.tmp";
/// The form of the record that this version writes; a newer one is not read.
const SCHEMA: u32 = 1;
/// Most bytes of the record.
const RECORD_BYTES_MAX: u64 = 256 * 1024;

/// How the skill comes into a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Means {
    /// A link into the folder of a release.
    Link,
    /// A copy with a mark that names the release.
    Copy,
}

impl Means {
    /// The one of this system. Windows has links for an administrator and in developer mode alone, so it gets copies, on
    /// every PC alike.
    pub const HERE: Self = if cfg!(unix) { Self::Link } else { Self::Copy };
}

/// One thing the app made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Made {
    /// Where it is.
    pub(crate) path: PathBuf,
    /// How it was made.
    pub(crate) means: Means,
    /// The release it is of.
    pub(crate) release: String,
    /// The skill's folder in that release: where a link leads, or what was copied.
    pub(crate) from: PathBuf,
    /// The files of a copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) files: Vec<MadeFile>,
}

/// A file of a copy as it was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MadeFile {
    /// Its path in the copy, with `/`.
    pub(crate) name: String,
    /// The SHA-256 of its bytes, as hexadecimal digits.
    pub(crate) sha256: String,
}

/// All the app made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    schema: u32,
    /// Two for one path while it is renewed: the old and the new.
    #[serde(default)]
    pub(crate) made: Vec<Made>,
}

impl Default for Record {
    fn default() -> Self {
        Self { schema: SCHEMA, made: Vec::new() }
    }
}

impl Record {
    /// The record of the install at `root`; an empty one where there is none.
    pub(crate) fn read(root: &Path) -> Result<Self, SkillError> {
        let path = root.join(RECORD_FILE);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(SkillError::at(&path)(error)),
        };
        let mut text = String::new();
        file.take(RECORD_BYTES_MAX + 1).read_to_string(&mut text).map_err(SkillError::at(&path))?;
        let bad = |why: String| SkillError::BadRecord { path: path.clone(), why };
        if text.len() as u64 > RECORD_BYTES_MAX {
            return Err(bad(format!("it has more than {RECORD_BYTES_MAX} bytes")));
        }
        let record: Self = toml::from_str(&text).map_err(|error| bad(error.to_string()))?;
        if record.schema > SCHEMA {
            return Err(bad("a newer version of the app wrote it".to_owned()));
        }
        // these are taken away by name, so none may lead out of the copy
        let is_inside = |file: &MadeFile| {
            let mut parts = Path::new(&file.name).components();
            !file.name.is_empty() && parts.all(|part| matches!(part, Component::Normal(_)))
        };
        if !record.made.iter().flat_map(|made| &made.files).all(is_inside) {
            return Err(bad("it names a file outside a copy".to_owned()));
        }
        Ok(record)
    }

    /// Writes it as the record of the install at `root`.
    pub(crate) fn write(&self, root: &Path) -> Result<(), SkillError> {
        let (path, new) = (root.join(RECORD_FILE), root.join(NEW_FILE));
        let bad = |why: String| SkillError::BadRecord { path: path.clone(), why };
        let text = toml::to_string(self).map_err(|error| bad(error.to_string()))?;
        let written = File::create(&new).and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        });
        written.map_err(SkillError::at(&new))?;
        fs::rename(&new, &path).map_err(SkillError::at(&path))
    }

    /// What it says was made at `path`.
    pub(crate) fn at<'a>(&'a self, path: &'a Path) -> impl Iterator<Item = &'a Made> {
        self.made.iter().filter(move |made| made.path == path)
    }

    /// Forgets what was made at `path` but `kept`.
    pub(crate) fn keep_only(&mut self, path: &Path, kept: Option<&Made>) {
        self.made.retain(|made| made.path != path || Some(made) == kept);
    }
}

/// Keeps every other app of this install from changing the record and what it names, for as long as the file is held.
pub(crate) fn lock(root: &Path) -> Result<File, SkillError> {
    let path = root.join(LOCK_FILE);
    let file = File::options().create(true).truncate(false).write(true).open(&path);
    let file = file.map_err(SkillError::at(&path))?;
    file.lock().map_err(SkillError::at(&path))?;
    Ok(file)
}

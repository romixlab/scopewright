//! The skill of an install, and whose hand it takes to install it.

use crate::look::{self, Look};
use crate::record::{Means, Record};
use crate::{SkillError, copy};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The skill's folder in a release and in the repository, with `/`.
pub const SKILL_FOLDER: &str = "skills/scopewright";
/// The file without which a folder is no skill.
const SKILL_FILE: &str = "SKILL.md";

/// Shows that the person asked for it just now, with their own hand. A command of the app, a script or a setting has none.
///
/// Each of the two is called in one place alone, which a test of the app holds.
#[derive(Debug)]
#[non_exhaustive]
pub struct PersonsHand;

impl PersonsHand {
    /// The person clicked the button in the window.
    #[must_use]
    pub fn at_the_window() -> Self {
        Self
    }

    /// The person typed the answer at a terminal.
    #[must_use]
    pub fn at_a_terminal() -> Self {
        Self
    }
}

/// A skill to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The release it is part of.
    pub release: String,
    /// Its folder in that release.
    pub folder: PathBuf,
}

impl Offer {
    /// The skill in the folder `dir` of `release`; why there is none to install otherwise.
    fn of(release: &str, dir: &Path) -> Result<Self, String> {
        let folder = dir.join(SKILL_FOLDER);
        let is_there = is_folder(&folder) && fs::symlink_metadata(folder.join(SKILL_FILE)).is_ok_and(|file| file.is_file());
        if is_there {
            return Ok(Self { release: release.to_owned(), folder });
        }
        Err(format!("release {release} has no skill for coding agents with it, so there is none to install"))
    }
}

/// Whether `path` is a folder itself, no link to one.
pub(crate) fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}

/// The skill of an install, and the home folder it goes to.
#[derive(Debug, Clone)]
pub struct Skill {
    /// The person's home folder.
    pub(crate) home: PathBuf,
    /// The install's folder, where the record lies.
    pub(crate) root: PathBuf,
    /// The skill of the release to install, or why there is none.
    pub(crate) offer: Result<Offer, String>,
    pub(crate) means: Means,
}

impl Skill {
    /// The skill for the agents of the person whose home folder is `home`, from the install at `root`. `release` is the one that
    /// counts there, by name and folder; `None` where nothing is installed.
    #[must_use]
    pub fn new(home: PathBuf, root: PathBuf, release: Option<(&str, &Path)>) -> Self {
        let none = || Err("Scopewright is not installed here, so there is no skill that stays with it: install a release first".to_owned());
        let offer = release.map_or_else(none, |(name, dir)| Offer::of(name, dir));
        Self { home, root, offer, means: Means::HERE }
    }

    /// The same, put in place by `means`: for a test of what another system does.
    #[must_use]
    pub fn by(self, means: Means) -> Self {
        Self { means, ..self }
    }

    /// What is at each place now, and what an install would do there. It reads, and changes nothing.
    ///
    /// # Errors
    ///
    /// The home folder is no folder of its own, or a folder or the record does not read.
    pub fn look(&self) -> Result<Look, SkillError> {
        look::look(self, &Record::read(&self.root)?)
    }
}

/// Copies the skill of the unpacked release `from` into the folder `to` of a kept one, which has none yet. A release without a
/// skill has none to copy.
///
/// # Errors
///
/// A file does not read or cannot be written.
pub fn carry(from: &Path, to: &Path) -> Result<(), SkillError> {
    let (from, to) = (from.join(SKILL_FOLDER), to.join(SKILL_FOLDER));
    if !is_folder(&from) {
        return Ok(());
    }
    let texts = copy::texts(&from)?;
    match fs::symlink_metadata(&to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(SkillError::at(&to)(error)),
        Ok(_) => return Err(SkillError::BadSkill { path: to, why: "is there already" }),
    }
    fs::create_dir_all(&to).map_err(SkillError::at(&to))?;
    copy::write_in(&to, &texts)
}

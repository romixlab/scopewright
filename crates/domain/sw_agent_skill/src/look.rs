//! What is in the folders of the agents now, and what an install would do there.

use crate::record::{Made, Means, Record};
use crate::{Offer, Skill, SkillError, copy};
use core::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The name of the skill's folder where agents look for it.
const NAME: &str = "scopewright";

/// The agents that read one folder of skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Those that read the folder many agents share.
    Shared,
    /// Claude Code.
    Claude,
}

impl Reader {
    /// Each of them.
    pub const ALL: [Self; 2] = [Self::Shared, Self::Claude];

    /// Who reads it, in words.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Shared => "Codex, Gemini and other agents",
            Self::Claude => "Claude Code",
        }
    }

    /// Its folder in the home folder, and the one of skills in that.
    fn folders(self) -> [&'static str; 2] {
        match self {
            Self::Shared => [".agents", "skills"],
            Self::Claude => [".claude", "skills"],
        }
    }
}

/// What the app did not make and leaves alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Foreign {
    /// A folder.
    Folder,
    /// A file, or another thing that is no folder.
    File,
    /// A link that leads there.
    Link(PathBuf),
    /// A copy the app made, which somebody changed since.
    ChangedCopy,
}

/// Why nothing can be made in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closed {
    /// A folder on the way is a link.
    Link {
        /// The link.
        folder: PathBuf,
        /// Where it leads.
        leads_to: PathBuf,
    },
    /// Something on the way is no folder.
    NoFolder(PathBuf),
    /// The person has no right to write into this folder, or to look into it.
    NoRight(PathBuf),
}

/// How one place stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Nothing is there.
    Free {
        /// The folders an install makes on the way, the outer one first.
        makes: Vec<PathBuf>,
    },
    /// The app made what is there.
    Made {
        /// The release it is of.
        release: String,
        /// It is of the release that counts now, and whole.
        is_current: bool,
    },
    /// Somebody else's.
    Foreign(Foreign),
    /// The agent is not set up: this folder of its own is not there.
    NotSetUp(PathBuf),
    /// Nothing can be made there.
    Closed(Closed),
}

/// One place where agents look for the skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// Who reads it.
    pub reader: Reader,
    /// Its path.
    pub path: PathBuf,
    /// How it stands.
    pub state: State,
}

/// All places, and the skill there is to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The skill, or why there is none to install.
    pub offer: Result<Offer, String>,
    /// How it is put in place.
    pub means: Means,
    /// The places.
    pub spots: Vec<Spot>,
}

impl Look {
    /// Why an install would write nothing; `None` where it would.
    #[must_use]
    pub fn no_install(&self) -> Option<String> {
        if let Err(why) = &self.offer {
            return Some(why.clone());
        }
        let writes = |spot: &Spot| matches!(spot.state, State::Free { .. } | State::Made { is_current: false, .. });
        if self.spots.iter().any(writes) {
            return None;
        }
        let is_made = self.spots.iter().any(|spot| matches!(spot.state, State::Made { .. }));
        let why = if is_made {
            "It is installed, and of this release"
        } else {
            "No place is free for it; what is there says why"
        };
        Some(why.to_owned())
    }

    /// Why there is nothing to take away; `None` where there is.
    #[must_use]
    pub fn no_remove(&self) -> Option<&'static str> {
        let is_made = self.spots.iter().any(|spot| matches!(spot.state, State::Made { .. }));
        (!is_made).then_some("Nothing is there that the app made")
    }

    /// What an install does at `spot`, or why it leaves it, in a sentence a person reads before they say yes.
    #[must_use]
    pub fn told(&self, spot: &Spot) -> String {
        match &spot.state {
            State::Free { makes } => self.told_free(makes),
            State::Made { release, is_current: true } => format!("installed, of release {release}"),
            State::Made { release, is_current: false } => match &self.offer {
                Ok(offer) => format!("installed, of release {release}; an install leads it to release {}", offer.release),
                Err(_) => format!("installed, of release {release}"),
            },
            State::Foreign(foreign) => foreign.to_string(),
            State::NotSetUp(folder) => format!("left out: {} is not there, so {} is not set up", folder.display(), spot.reader.name()),
            State::Closed(closed) => closed.to_string(),
        }
    }

    /// What an install does at a free place, once it made the folders `makes`.
    fn told_free(&self, makes: &[PathBuf]) -> String {
        let Ok(offer) = &self.offer else {
            return "nothing is there".to_owned();
        };
        let what = match self.means {
            Means::Link => "a link to",
            Means::Copy => "a copy, renewed with each release, of",
        };
        let mut told = format!("nothing is there; an install makes {what} {}", offer.folder.display());
        if !makes.is_empty() {
            let makes: Vec<String> = makes.iter().map(|folder| folder.display().to_string()).collect();
            told.push_str(", and first the folder ");
            told.push_str(&makes.join(" and "));
        }
        told
    }
}

impl fmt::Display for Foreign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let then = "Move it away yourself if the app's skill should be there";
        match self {
            Self::Folder => write!(f, "left alone: a folder that Scopewright did not make. {then}"),
            Self::File => write!(f, "left alone: a file that Scopewright did not make. {then}"),
            Self::Link(leads_to) => {
                write!(f, "left alone: a link to {} that Scopewright did not make. {then}", leads_to.display())
            }
            Self::ChangedCopy => write!(
                f,
                "left alone: Scopewright's copy, but a file in it was changed or added since, so it is not renewed. Keep what you \
                 need of it, then move the folder away yourself"
            ),
        }
    }
}

impl fmt::Display for Closed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link { folder, leads_to } => write!(
                f,
                "left alone: {} is a link to {}, and Scopewright writes through no link. To have the skill there, copy its path and \
                 link it yourself",
                folder.display(),
                leads_to.display()
            ),
            Self::NoFolder(path) => write!(f, "left alone: {} is no folder", path.display()),
            Self::NoRight(folder) => {
                write!(f, "left alone: you have no right to write into {}. Change that, then look again", folder.display())
            }
        }
    }
}

/// How the places of `skill` stand, with what `record` says the app made.
pub(crate) fn look(skill: &Skill, record: &Record) -> Result<Look, SkillError> {
    check_home(&skill.home)?;
    let spot = |reader: Reader| {
        let [own, skills] = reader.folders();
        let path = skill.home.join(own).join(skills).join(NAME);
        let state = state(skill, record, (reader, &path))?;
        Ok(Spot { reader, path, state })
    };
    let spots = Reader::ALL.into_iter().map(spot).collect::<Result<_, SkillError>>()?;
    Ok(Look { offer: skill.offer.clone(), means: skill.means, spots })
}

/// Refuses a `home` that is no folder of its own.
fn check_home(home: &Path) -> Result<(), SkillError> {
    let missing = || SkillError::NoHome(home.to_owned());
    if !home.is_absolute() {
        return Err(missing());
    }
    let found = match fs::symlink_metadata(home) {
        Ok(found) => found,
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(missing()),
        Err(error) => return Err(SkillError::at(home)(error)),
    };
    if found.is_symlink() {
        let leads_to = fs::read_link(home).map_err(SkillError::at(home))?;
        return Err(SkillError::HomeIsALink { home: home.to_owned(), leads_to });
    }
    if found.is_dir() { Ok(()) } else { Err(missing()) }
}

/// What is at a path.
enum Found {
    Nothing,
    Folder { is_read_only: bool },
    Link(PathBuf),
    Other,
    NoRight,
}

/// What is at `path` itself, no link followed.
fn found(path: &Path) -> Result<Found, SkillError> {
    let found = match fs::symlink_metadata(path) {
        Ok(found) => found,
        Err(error) => {
            return match error.kind() {
                ErrorKind::NotFound => Ok(Found::Nothing),
                ErrorKind::PermissionDenied => Ok(Found::NoRight),
                _ => Err(SkillError::at(path)(error)),
            };
        }
    };
    if found.is_symlink() {
        return fs::read_link(path).map(Found::Link).map_err(SkillError::at(path));
    }
    // Windows keeps this flag on folders for its own use: it stops nobody there from writing
    let is_read_only = cfg!(unix) && found.permissions().readonly();
    Ok(if found.is_dir() {
        Found::Folder { is_read_only }
    } else {
        Found::Other
    })
}

/// How the place `path` of `reader` stands.
fn state(skill: &Skill, record: &Record, (reader, path): (Reader, &Path)) -> Result<State, SkillError> {
    let no_right = match way(&skill.home, reader)? {
        Way::There { no_right } => no_right,
        Way::Makes(makes) => return Ok(State::Free { makes }),
        Way::Shut(state) => return Ok(state),
    };
    Ok(match found(path)? {
        // what is there already is told as it is; only a new thing needs the right to write
        Found::Nothing => no_right.map_or(State::Free { makes: Vec::new() }, |folder| State::Closed(Closed::NoRight(folder))),
        Found::NoRight => State::Closed(Closed::NoRight(path.to_owned())),
        Found::Other => State::Foreign(Foreign::File),
        Found::Link(leads_to) => link_state(skill, record, (path, leads_to)),
        Found::Folder { .. } => folder_state(skill, record, path),
    })
}

/// The state of a link at `path` that leads to `leads_to`: the app's where the record says that it made this very one.
fn link_state(skill: &Skill, record: &Record, (path, leads_to): (&Path, PathBuf)) -> State {
    let ours = record.at(path).find(|made| made.means == Means::Link && made.from == leads_to);
    ours.map_or_else(|| State::Foreign(Foreign::Link(leads_to.clone())), |made| made_state(skill, made, true))
}

/// The state of a folder at `path`: the app's where it is a copy that is still as recorded.
fn folder_state(skill: &Skill, record: &Record, path: &Path) -> State {
    let copies = || record.at(path).filter(|made| made.means == Means::Copy);
    if let Some(made) = copies().find(|made| copy::is_as_made(path, &made.files)) {
        let is_whole = made.files.iter().all(|file| path.join(&file.name).is_file());
        return made_state(skill, made, is_whole);
    }
    let was_ours = copies().next().is_some();
    State::Foreign(if was_ours { Foreign::ChangedCopy } else { Foreign::Folder })
}

/// The state of what the app `made`.
fn made_state(skill: &Skill, made: &Made, is_whole: bool) -> State {
    let is_of = |offer: &Offer| offer.folder == made.from && offer.release == made.release;
    State::Made {
        release: made.release.clone(),
        is_current: is_whole && skill.offer.as_ref().is_ok_and(is_of),
    }
}

/// The way from the home folder to the skills of an agent.
enum Way {
    /// Its folders are there. The person may not write into the last one, where that is told.
    There { no_right: Option<PathBuf> },
    /// These are to be made first, the outer one first.
    Makes(Vec<PathBuf>),
    /// It leads nowhere, and the place stands so.
    Shut(State),
}

/// The way from `home` to the skills of `reader`. No folder on it may be a link: it would lead out of the home folder, or into one
/// that somebody else keeps.
fn way(home: &Path, reader: Reader) -> Result<Way, SkillError> {
    let [own, skills] = reader.folders();
    let own = home.join(own);
    let skills = own.join(skills);
    let (mut last, mut is_closed) = (home.to_owned(), is_read_only(home)?);
    for folder in [&own, &skills] {
        match found(folder)? {
            Found::Folder { is_read_only } => (last, is_closed) = (folder.clone(), is_read_only),
            Found::Nothing if reader == Reader::Claude && *folder == own => return Ok(Way::Shut(State::NotSetUp(own.clone()))),
            Found::Nothing if !is_closed => {
                let is_missing = |of: &PathBuf| of.starts_with(folder);
                return Ok(Way::Makes([own.clone(), skills.clone()].into_iter().filter(is_missing).collect()));
            }
            other => return Ok(Way::Shut(State::Closed(closed(other, folder, last)))),
        }
    }
    Ok(Way::There { no_right: is_closed.then_some(last) })
}

/// Why `found` at `folder` ends the way there; `last` is the folder above it.
fn closed(found: Found, folder: &Path, last: PathBuf) -> Closed {
    match found {
        Found::Link(leads_to) => Closed::Link { folder: folder.to_owned(), leads_to },
        Found::Other => Closed::NoFolder(folder.to_owned()),
        Found::Nothing | Found::NoRight | Found::Folder { .. } => Closed::NoRight(last),
    }
}

/// Whether `folder` is one that nobody may write into.
fn is_read_only(folder: &Path) -> Result<bool, SkillError> {
    Ok(matches!(found(folder)?, Found::Folder { is_read_only: true }))
}

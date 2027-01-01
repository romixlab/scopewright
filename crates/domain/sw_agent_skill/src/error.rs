//! Why nothing was done.

use core::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Why the skill could not be looked for, put in place or taken away.
#[derive(Debug)]
pub enum SkillError {
    /// The home folder is not there, or its path does not start at the root.
    NoHome(PathBuf),
    /// The home folder is a link.
    HomeIsALink {
        /// The home folder.
        home: PathBuf,
        /// Where it leads.
        leads_to: PathBuf,
    },
    /// There is no skill to install, for this reason.
    NotOffered(String),
    /// What is in the folders is not what the person was shown.
    Changed,
    /// A file or a folder could not be read or written.
    Io {
        /// Its path.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The skill's own files in the release are not what a release has.
    BadSkill {
        /// The file or the folder.
        path: PathBuf,
        /// What is wrong with it.
        why: &'static str,
    },
    /// The record of what the app made does not read.
    BadRecord {
        /// The record.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
}

impl SkillError {
    /// Makes the error of `path` from its cause.
    pub(crate) fn at(path: &Path) -> impl Fn(io::Error) -> Self + '_ {
        move |source| Self::Io { path: path.to_owned(), source }
    }
}

impl fmt::Display for SkillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHome(home) => write!(f, "the home folder {} is not there, so nothing is written", home.display()),
            Self::HomeIsALink { home, leads_to } => write!(
                f,
                "the home folder {} is a link to {}. The app writes only into a home folder that is no link: start it with the \
                 home folder set to that path",
                home.display(),
                leads_to.display(),
            ),
            Self::NotOffered(why) => f.write_str(why),
            Self::Changed => f.write_str("the folders changed since they were shown, so nothing was written: look again"),
            Self::Io { path, source } if source.kind() == io::ErrorKind::PermissionDenied => {
                write!(f, "you have no right to change {}: {source}", path.display())
            }
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::BadSkill { path, why } => write!(f, "the release's own skill cannot be used: {} {why}", path.display()),
            Self::BadRecord { path, why } => write!(
                f,
                "the record of what the app made, {}, does not read: {why}. Nothing is changed without it; remove the skill's links or \
                 copies by hand",
                path.display()
            ),
        }
    }
}

impl core::error::Error for SkillError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

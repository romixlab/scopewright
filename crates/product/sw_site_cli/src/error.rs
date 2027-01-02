//! Why the pages could not be made or served.

use std::fmt;
use std::path::PathBuf;
use ve_release::manifest::{KeyError, Refused};
use ww_si::Bytes;

/// Something a page says or asks for that it must not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The page or the file it is in.
    pub at: String,
    /// What is wrong, as a sentence without its full stop.
    pub what: String,
}

impl Problem {
    pub(crate) fn new(at: &str, what: impl Into<String>) -> Self {
        Self { at: at.to_owned(), what: what.into() }
    }
}

/// Why the site could not be made or served.
#[derive(Debug)]
pub enum Error {
    /// A file or folder could not be read or written.
    File(PathBuf, std::io::Error),
    /// A source is larger than any of its kind should be.
    TooLarge(PathBuf, Bytes<u64>),
    /// The lines between `+++` at the top of a page are no TOML with its title, description and address.
    Front(PathBuf, toml::de::Error),
    /// One of the lists the pages are made from, such as `site/facts.toml`, is not understood.
    List(&'static str, toml::de::Error),
    /// `site/pictures/shots.json` is not understood.
    Shots(serde_json::Error),
    /// The keys in `deploy/release-keys` are none.
    Keys(KeyError),
    /// The release's manifest or its signature is refused.
    Release(PathBuf, Refused),
    /// The web build's manifest is no JSON.
    Web(PathBuf, serde_json::Error),
    /// The pages are not fit to be published, and nothing was written.
    Problems(Vec<Problem>),
    /// The compressed files could not be written, or the address could not be served on.
    Served(sw_web_cli::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path, error) => write!(f, "{}: {error}", path.display()),
            Self::TooLarge(path, size) => write!(f, "{}: larger than {} bytes", path.display(), size.get()),
            Self::Front(path, error) => write!(f, "{}: the lines between +++ are not understood: {error}", path.display()),
            Self::List(path, error) => write!(f, "{path}: {error}"),
            Self::Shots(error) => write!(f, "site/pictures/shots.json: {error}"),
            Self::Keys(error) => write!(f, "the keys in deploy/release-keys are none: {error}"),
            Self::Release(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Web(path, error) => write!(f, "{}: the manifest is no JSON: {error}", path.display()),
            Self::Problems(problems) => {
                write!(f, "the pages are not fit to be published, so nothing was written; problems: {}", problems.len())
            }
            Self::Served(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(_, error) => Some(error),
            Self::Front(_, error) | Self::List(_, error) => Some(error),
            Self::Keys(error) => Some(error),
            Self::Release(_, error) => Some(error),
            Self::Shots(error) | Self::Web(_, error) => Some(error),
            Self::Served(error) => Some(error),
            Self::TooLarge(..) | Self::Problems(_) => None,
        }
    }
}

impl From<sw_web_cli::Error> for Error {
    fn from(error: sw_web_cli::Error) -> Self {
        Self::Served(error)
    }
}

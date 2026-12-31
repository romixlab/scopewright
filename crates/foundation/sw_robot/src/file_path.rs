//! Paths inside the folder a robot is read from: a robot file cannot name anything outside it.

use exact_units::Bytes;
use std::fmt;

/// The longest path.
const PATH_LEN_MAX: Bytes<u64> = Bytes::new(1_024);
/// How much of a refused path an error repeats, in characters.
const TOLD_LEN_MAX: usize = 120;

/// The path of a file inside the folder of a robot: names with `/` between them, never `..`, never from the root of a
/// drive.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FilePath(String);

/// A path that a robot file must not name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError {
    /// The path as the file has it, cut short where it is long.
    pub path: String,
    /// What is wrong with it.
    pub flaw: PathFlaw,
}

/// What is wrong with a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathFlaw {
    /// It names no file.
    Empty,
    /// It is longer than a path may be.
    TooLong,
    /// It starts at the root of a drive, or names a drive or another PC.
    Absolute,
    /// It goes up with `..`.
    Up,
    /// It has a character or a name that not every system takes for a plain file name.
    Name,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flaw = match self.flaw {
            PathFlaw::Empty => "names no file",
            PathFlaw::TooLong => "is too long",
            PathFlaw::Absolute => "is an absolute path; a robot may only name files inside its folder",
            PathFlaw::Up => "goes up with \"..\"; a robot may only name files inside its folder",
            PathFlaw::Name => "is no plain file name",
        };
        write!(f, "the path {:?} {flaw}", self.path)
    }
}

impl std::error::Error for PathError {}

/// `text` as an error repeats it.
pub(crate) fn told(text: &str) -> String {
    text.chars().take(TOLD_LEN_MAX).collect()
}

impl FilePath {
    /// The path `text`, with `/` or `\` between its names.
    pub fn new(text: &str) -> Result<Self, PathError> {
        let refuse = |flaw| PathError { path: told(text), flaw };
        if Bytes::new(text.len() as u64) > PATH_LEN_MAX {
            return Err(refuse(PathFlaw::TooLong));
        }
        if is_absolute(text) {
            return Err(refuse(PathFlaw::Absolute));
        }
        let mut path = String::with_capacity(text.len());
        for name in text.split(['/', '\\']) {
            match name {
                "" | "." => continue,
                ".." => return Err(refuse(PathFlaw::Up)),
                _ if !is_plain(name) => return Err(refuse(PathFlaw::Name)),
                _ => {}
            }
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(name);
        }
        if path.is_empty() {
            return Err(refuse(PathFlaw::Empty));
        }
        Ok(Self(path))
    }

    /// The path, with `/` between its names.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its names, from the folder inwards.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// The last of its names, that of the file itself.
    pub(crate) fn last(&self) -> &str {
        self.names().last().unwrap_or_default()
    }
}

impl fmt::Display for FilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether it starts at a root: `/x`, `\\pc\x`, `C:\x` or `C:x`.
fn is_absolute(text: &str) -> bool {
    let mut letters = text.chars();
    let is_drive = letters.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && letters.next() == Some(':');
    text.starts_with(['/', '\\']) || is_drive
}

/// Whether `name` is a file name and nothing else on Linux, macOS and Windows.
///
/// Windows drops dots and spaces at the end, so `.. ` would go up; it reads `:` as a stream of a file, and a few names
/// as devices in every folder.
fn is_plain(name: &str) -> bool {
    let has_odd = name.contains(|letter: char| letter.is_control() || matches!(letter, ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    !has_odd && !name.ends_with(['.', ' ']) && !is_device(name)
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_port = |start: &str| {
        let number = stem.strip_prefix(start).map(|rest| rest.chars().collect::<Vec<_>>());
        matches!(number.as_deref(), Some(['0'..='9' | '¹' | '²' | '³']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || is_port("COM") || is_port("LPT")
}

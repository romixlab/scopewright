//! Which name an entry or a file taken out may have.
//!
//! A name comes from anyone: a file dropped, an agent, a project of a stranger. One that passes here is one part of a path
//! on every system, reads as it is, and leads nowhere else.

use std::fmt;

/// Longest name, in bytes: what the common file systems take.
pub const NAME_BYTES_MAX: usize = 255;

/// The names of devices of Windows, which no file has there, also with an ending. Those with a number follow in
/// [NUMBERED].
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
/// The devices of Windows that a digit from 1 to 9 follows.
const NUMBERED: [&str; 2] = ["com", "lpt"];

/// A name that passed [check]: one part of a path, on every system.
///
/// ```
/// use sw_data::names::{NameError, check};
///
/// assert_eq!(check("setup photo.jpg").unwrap().as_str(), "setup photo.jpg");
/// assert_eq!(check("../.bashrc"), Err(NameError::Separator('/')));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SafeName<'a>(&'a str);

impl<'a> SafeName<'a> {
    /// The name.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.0
    }
}

impl fmt::Display for SafeName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Why a name is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// It is empty.
    Empty,
    /// It has more than [NAME_BYTES_MAX] bytes.
    TooLong,
    /// It is `.` or `..`.
    Folder,
    /// It holds a character that separates the parts of a path on some system.
    Separator(char),
    /// It holds a character that shows nothing or turns the direction of the text, so it reads as another name.
    Unseen(char),
    /// It is a device on Windows: `NUL`, `COM1`.
    Device,
    /// It ends in a dot or a space, which Windows drops.
    End,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the name is empty"),
            Self::TooLong => write!(f, "the name has more than {NAME_BYTES_MAX} bytes"),
            Self::Folder => f.write_str("the name is that of a folder"),
            Self::Separator(c) => write!(f, "the name holds {c:?}, which separates the parts of a path"),
            Self::Unseen(c) => write!(f, "the name holds U+{:04X}, which is not seen", u32::from(*c)),
            Self::Device => f.write_str("the name is that of a device on Windows"),
            Self::End => f.write_str("the name ends in a dot or a space"),
        }
    }
}

impl std::error::Error for NameError {}

/// Whether `c` shows nothing or turns the direction of the text around it.
const fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Whether `name` is a device of Windows, whatever its ending.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_lowercase();
    let is_numbered = |stem: &str| {
        let number = NUMBERED.iter().find_map(|device| stem.strip_prefix(device));
        number.is_some_and(|number| matches!(number, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"))
    };
    DEVICES.contains(&stem.as_str()) || is_numbered(&stem)
}

/// `name` as one part of a path, unchanged: a name is taken or refused, never mended.
///
/// # Errors
///
/// [NameError] for a name that is no part of a path on some system, or that reads as another one.
pub fn check(name: &str) -> Result<SafeName<'_>, NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > NAME_BYTES_MAX {
        return Err(NameError::TooLong);
    }
    if matches!(name, "." | "..") {
        return Err(NameError::Folder);
    }
    if let Some(c) = name.chars().find(|c| matches!(c, '/' | '\\' | ':')) {
        return Err(NameError::Separator(c));
    }
    if let Some(c) = name.chars().find(|c| is_unseen(*c)) {
        return Err(NameError::Unseen(c));
    }
    if is_device(name) {
        return Err(NameError::Device);
    }
    if name.ends_with(['.', ' ']) {
        return Err(NameError::End);
    }
    Ok(SafeName(name))
}

//! Layout names: each is a file name in the layouts folder, so a name never names another path.

use core::fmt;
use sw_api_types::LAYOUT_NAME_MAX;

/// Names Windows keeps for devices, whatever follows the first dot.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4",
    "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The name of a saved layout: letters and digits first, then also spaces and `-_.,+()`, never at the end a space
/// or a dot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayoutName(String);

/// Why a name is no layout name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// The name is empty.
    Empty,
    /// The name is longer than [LAYOUT_NAME_MAX] bytes.
    TooLong,
    /// The name holds a character a layout name may not.
    Character(char),
    /// The name starts with something other than a letter or a digit.
    Start,
    /// The name ends with a space or a dot.
    End,
    /// Windows keeps the name for a device.
    Reserved,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a layout name is not empty"),
            Self::TooLong => write!(f, "a layout name has at most {LAYOUT_NAME_MAX} bytes"),
            Self::Character(c) => write!(f, "a layout name holds no {c:?}"),
            Self::Start => f.write_str("a layout name starts with a letter or a digit"),
            Self::End => f.write_str("a layout name ends with no space or dot"),
            Self::Reserved => f.write_str("the name is kept for a device"),
        }
    }
}

impl core::error::Error for NameError {}

impl LayoutName {
    /// `name`, checked.
    ///
    /// # Errors
    ///
    /// [NameError] for a name that could name another path or a device.
    pub fn new(name: &str) -> Result<Self, NameError> {
        if name.is_empty() {
            return Err(NameError::Empty);
        }
        if name.len() > LAYOUT_NAME_MAX {
            return Err(NameError::TooLong);
        }
        if let Some(c) = name.chars().find(|&c| !allowed(c)) {
            return Err(NameError::Character(c));
        }
        if !name.starts_with(char::is_alphanumeric) {
            return Err(NameError::Start);
        }
        if name.ends_with([' ', '.']) {
            return Err(NameError::End);
        }
        let stem = name.split_once('.').map_or(name, |(stem, _)| stem).trim_end();
        if RESERVED.iter().any(|reserved| stem.eq_ignore_ascii_case(reserved)) {
            return Err(NameError::Reserved);
        }
        Ok(Self(name.to_owned()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LayoutName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A character a layout name may hold.
fn allowed(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | ',' | '+' | '(' | ')')
}

#[cfg(test)]
mod tests {
    use super::{LayoutName, NameError};

    #[test]
    fn a_plain_name_is_one() {
        let name = LayoutName::new("UART debug (PW-1) v2.1").expect("a plain name");
        assert_eq!(name.as_str(), "UART debug (PW-1) v2.1");
        assert!(LayoutName::new("Пробник").is_ok(), "letters of any script");
    }

    #[test]
    fn a_name_never_names_another_path() {
        for (name, error) in [
            ("", NameError::Empty),
            ("../x", NameError::Character('/')),
            ("..", NameError::Start),
            (".hidden", NameError::Start),
            ("a\\b", NameError::Character('\\')),
            ("c:x", NameError::Character(':')),
            ("a\0", NameError::Character('\0')),
            ("a\n", NameError::Character('\n')),
            ("trailing.", NameError::End),
            ("trailing ", NameError::End),
            ("NUL", NameError::Reserved),
            ("com1.json", NameError::Reserved),
        ] {
            assert_eq!(LayoutName::new(name), Err(error), "{name:?}");
        }
        assert_eq!(LayoutName::new(&"a".repeat(65)), Err(NameError::TooLong));
    }
}

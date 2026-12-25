//! Why a guess was made, how sure it is, and what else fits.

use std::fmt;

/// How sure a guess is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sureness {
    /// The first bytes of the file show it, and nothing else fits them.
    Sure,
    /// It is the usual reading, but a later line or a person may know better.
    #[default]
    Likely,
    /// Another reading fits as well and gives other values: a person has to choose.
    Open,
}

/// Its name for a person: `sure`, `likely` or `open`.
impl fmt::Display for Sureness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Sure => "sure",
            Self::Likely => "likely",
            Self::Open => "open",
        })
    }
}

/// Why a choice was made: a few words for a tooltip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reason {
    /// What speaks for it: `3 cells in each of 4 lines`.
    pub text: String,
    /// How sure it is.
    pub sure: Sureness,
    /// The other reading that fits, where there is one: `"1,234" is 1234 with a comma between thousands`.
    pub other: Option<String>,
}

impl Reason {
    pub(crate) fn sure(text: impl Into<String>) -> Self {
        Self { text: text.into(), sure: Sureness::Sure, other: None }
    }

    pub(crate) fn likely(text: impl Into<String>) -> Self {
        Self { text: text.into(), sure: Sureness::Likely, other: None }
    }

    pub(crate) fn open(text: impl Into<String>, other: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            sure: Sureness::Open,
            other: Some(other.into()),
        }
    }

    /// The same with another reading, if there is one.
    pub(crate) fn or(self, other: Option<String>) -> Self {
        Self { other, ..self }
    }
}

/// The reason, and the other reading behind it: `the day comes first, or: ...`.
impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)?;
        match &self.other {
            Some(other) => write!(f, ", or: {other}"),
            None => Ok(()),
        }
    }
}

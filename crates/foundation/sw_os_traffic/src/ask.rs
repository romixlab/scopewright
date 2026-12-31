//! What a person agrees to have opened, as the values of a setting.

use crate::{Reach, SOURCES_MAX, Source};
use std::fmt;

/// The value beside the sources that takes the packets for other PCs too. No card has a colon in its name.
const REACH_ALL: &str = "reach:all";

/// The sources of a capture and which of their packets are taken: all that a person has to agree to.
///
/// It is written as values, `eth0`, `usb:1` and `reach:all`, and nothing else widens what a capture sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// The sources, each once: at most [`SOURCES_MAX`].
    pub sources: Vec<Source>,
    /// Which packets of the network cards are taken.
    pub reach: Reach,
}

/// Why values are no [`Ask`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskError {
    /// More sources than one capture takes.
    TooMany,
    /// A value names no source.
    NoSource(String),
    /// A value is there twice.
    Twice(String),
}

impl Ask {
    /// It as the values of a setting.
    pub fn values(&self) -> Vec<String> {
        let reach = (self.reach == Reach::All).then(|| REACH_ALL.to_owned());
        self.sources.iter().map(Source::id).chain(reach).collect()
    }

    /// What `values` ask for. None at all is an ask for no source.
    ///
    /// # Errors
    ///
    /// The value that is wrong, and why.
    pub fn of_values(values: &[String]) -> Result<Self, AskError> {
        let mut ask = Self { sources: Vec::new(), reach: Reach::Own };
        for value in values {
            let twice = || AskError::Twice(value.clone());
            if value == REACH_ALL {
                if ask.reach == Reach::All {
                    return Err(twice());
                }
                ask.reach = Reach::All;
                continue;
            }
            let source = Source::of_id(value).ok_or_else(|| AskError::NoSource(value.clone()))?;
            if ask.sources.contains(&source) {
                return Err(twice());
            }
            if ask.sources.len() == SOURCES_MAX {
                return Err(AskError::TooMany);
            }
            ask.sources.push(source);
        }
        Ok(ask)
    }
}

impl fmt::Display for AskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMany => write!(f, "At most {SOURCES_MAX} sources run in one capture."),
            Self::NoSource(value) => write!(f, "\"{}\" names no network card and no USB bus.", value.escape_debug()),
            Self::Twice(value) => write!(f, "\"{}\" is there twice.", value.escape_debug()),
        }
    }
}

impl std::error::Error for AskError {}

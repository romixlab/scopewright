//! Why a panel's call failed, and whether another try may get past it.

use std::fmt;
use ve_basics::calls::im_promise::Transient;
use wire_weaver::call::{CallError, Error, ErrorKind};

/// Why a panel's call failed, in words, and whether another try may get past it: what a panel's promises fail with,
/// so a read is tried again after a transient error (PLAT-53).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    text: String,
    transient: bool,
}

impl Failed {
    /// A failure said in `text` that another try does not get past.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), transient: false }
    }

    /// What went wrong, in words.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Failed {}

impl Transient for Failed {
    fn is_transient(&self) -> bool {
        self.transient
    }
}

impl From<Error> for Failed {
    fn from(error: Error) -> Self {
        Self { transient: error.kind().is_transient(), text: error.to_string() }
    }
}

impl<E: fmt::Display> From<CallError<E>> for Failed {
    fn from(error: CallError<E>) -> Self {
        Self {
            transient: error.kind().is_some_and(ErrorKind::is_transient),
            text: error.to_string(),
        }
    }
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_session_is_tried_again_its_own_refusal_is_not() {
        assert!(Failed::from(Error::new(ErrorKind::Unavailable, "busy")).is_transient());
        assert!(Failed::from(CallError::<String>::Overloaded(None)).is_transient());
        let refused = Failed::from(CallError::Api("no such tape".to_owned()));
        assert!(!refused.is_transient(), "the API's own error stays");
        assert_eq!(refused.text(), "no such tape");
    }
}

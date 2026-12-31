//! Why there is no capture.

use core::fmt;
use std::io;
use sw_os_traffic::Refused;

/// What ended the program, for its exit code and its one line on the standard error.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) refused: Refused,
    what: String,
    cause: Option<io::Error>,
}

impl Failure {
    /// `what` went wrong.
    pub(crate) fn new(refused: Refused, what: impl Into<String>) -> Self {
        Self { refused, what: what.into(), cause: None }
    }

    /// The system refused `what`.
    #[cfg(target_os = "linux")]
    pub(crate) fn of_system(what: impl Into<String>, cause: impl Into<io::Error>) -> Self {
        let cause = cause.into();
        let refused = match cause.kind() {
            io::ErrorKind::PermissionDenied => Refused::Rights,
            io::ErrorKind::NotFound => Refused::NoSource,
            _ => Refused::Failed,
        };
        Self { refused, what: what.into(), cause: Some(cause) }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)?;
        match &self.cause {
            Some(cause) => write!(f, ": {cause}"),
            None => Ok(()),
        }
    }
}

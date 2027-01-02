//! Why an update stopped, in words of the app.
//!
//! Portwright's errors name the commands of its own program and what to type next; the session says itself what gets a
//! dongle back. So only the first clause of each is kept in the text, and the whole error as the cause.

use core::fmt;
use futures_channel::oneshot::Canceled;
use portwright_core::Error as CoreError;
use portwright_core::release::ReleaseError;
use std::error::Error as StdError;
use std::io;
use sw_dfu::Step;

/// Most causes told one after another.
const CAUSES_MAX: usize = 4;

/// What Portwright's errors start with, which says nothing a person needs.
const PREFIXES: [&str; 4] = [
    "link to the device failed: ",
    "timed out: ",
    "incompatible firmware: ",
    "firmware update: ",
];

/// Why a Portwright was not updated.
#[derive(Debug)]
pub enum UpdateError {
    /// The latest release could not be found, fetched or trusted.
    Release(ReleaseError),
    /// The version of the latest release is too big a number.
    Version(core::num::TryFromIntError),
    /// The release asked for is not the one looked up last.
    NotLatest,
    /// The dongle is neither listed as one that runs nor found in its bootloader.
    Absent {
        /// Its serial number.
        serial: String,
    },
    /// It could not be opened or read before the update.
    Unreadable(CoreError),
    /// It runs a newer version than the latest release.
    Newer {
        /// The version it runs.
        runs: String,
    },
    /// It runs the latest release already.
    UpToDate {
        /// The version it runs.
        runs: String,
    },
    /// The update stopped in a step.
    Stopped {
        /// The step.
        step: Step,
        /// Why.
        source: CoreError,
    },
    /// The new firmware told a version that is none.
    Told(semver::Error),
    /// The thread of the update failed.
    Thread(ThreadError),
}

/// Why the thread of an update gave no answer.
#[derive(Debug)]
pub enum ThreadError {
    /// It did not start.
    Start(io::Error),
    /// It ended without one.
    Ended(Canceled),
}

impl fmt::Display for ThreadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start(error) => write!(f, "The update did not start: {error}."),
            Self::Ended(_) => f.write_str("The update ended without an answer."),
        }
    }
}

impl StdError for ThreadError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Start(error) => Some(error),
            Self::Ended(error) => Some(error),
        }
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Release(error) => f.write_str(&sentence(&causes(error))),
            Self::Version(_) => f.write_str("The version of the latest release is none this app can read."),
            Self::NotLatest => f.write_str("There is a newer release: check again."),
            Self::Absent { serial } => write!(f, "No dongle {serial} is plugged in, and none waits in its bootloader."),
            Self::Unreadable(error) => write!(f, "The dongle does not answer: {}.", clause(&error.to_string())),
            Self::Newer { runs } => write!(f, "It runs {runs}, newer than the latest release."),
            Self::UpToDate { runs } => write!(f, "It runs {runs} already."),
            Self::Stopped { step, source } => f.write_str(&stopped(*step, source)),
            Self::Told(_) => f.write_str("The new firmware tells no version."),
            Self::Thread(error) => error.fmt(f),
        }
    }
}

impl StdError for UpdateError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Release(error) => Some(error),
            Self::Version(error) => Some(error),
            Self::Unreadable(error) => Some(error),
            Self::Stopped { source, .. } => Some(source),
            Self::Told(error) => Some(error),
            // its text is this error's own
            Self::Thread(error) => error.source(),
            Self::NotLatest | Self::Absent { .. } | Self::Newer { .. } | Self::UpToDate { .. } => None,
        }
    }
}

impl From<ReleaseError> for UpdateError {
    fn from(error: ReleaseError) -> Self {
        Self::Release(error)
    }
}

impl From<ThreadError> for UpdateError {
    fn from(error: ThreadError) -> Self {
        Self::Thread(error)
    }
}

/// What stopped in `step`, and why.
fn stopped(step: Step, error: &CoreError) -> String {
    let why = clause(&error.to_string());
    let what = match (step, error) {
        // a refusal says itself what does not fit
        (_, CoreError::Incompatible(_)) | (Step::Check, _) => return sentence(&why),
        (Step::Restart, _) => "The dongle did not come up in its bootloader",
        (Step::Write, _) => "The write broke off",
        (Step::Back, _) => "The new firmware did not answer",
    };
    format!("{what}: {why}.")
}

/// `error` and its causes, one after another.
fn causes(error: &dyn StdError) -> String {
    let mut told = clause(&error.to_string());
    let mut next = error.source();
    for _ in 0..CAUSES_MAX {
        let Some(cause) = next else { break };
        told = format!("{told}: {}", clause(&cause.to_string()));
        next = cause.source();
    }
    told
}

/// The first clause of `text`, without the kind of the error before it: what follows is what to type.
fn clause(text: &str) -> String {
    let text = PREFIXES.iter().fold(text, |text, prefix| text.strip_prefix(prefix).unwrap_or(text));
    let end = text.find("; ").unwrap_or(text.len());
    text.get(..end).unwrap_or(text).trim_end_matches('.').to_owned()
}

/// `text` as a sentence. A file's name that it begins with stays as it is written.
fn sentence(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or_default();
    if word.trim_end_matches(['.', ':', ',']).contains('.') {
        return format!("{text}.");
    }
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), letters.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_leaves_the_name_of_a_file_alone() {
        assert_eq!(sentence("no device answers"), "No device answers.");
        assert_eq!(sentence("fw-1.2.0.elf: signed with another key"), "fw-1.2.0.elf: signed with another key.");
        assert_eq!(sentence("unplugged: try again"), "Unplugged: try again.");
    }

    #[test]
    fn a_link_that_broke_is_told_without_what_to_type() {
        let source = CoreError::Link("firmware update: the device is gone; go on with `pw fw first-flash`".to_owned());
        let error = UpdateError::Stopped { step: Step::Write, source };
        assert_eq!(error.to_string(), "The write broke off: the device is gone.");
        assert!(error.source().expect("the cause").to_string().contains("first-flash"), "the whole error is kept");
    }

    #[test]
    fn a_refusal_says_itself_what_does_not_fit() {
        let why = "the board is revision C, and the release is for revision B; nothing was written";
        let error = UpdateError::Stopped {
            step: Step::Check,
            source: CoreError::Incompatible(why.to_owned()),
        };
        assert_eq!(error.to_string(), "The board is revision C, and the release is for revision B.");
    }

    #[test]
    fn a_release_out_of_reach_names_its_cause() {
        let source = Box::new(io::Error::new(io::ErrorKind::NetworkUnreachable, "network is unreachable"));
        let error = UpdateError::Release(ReleaseError::Http { url: "https://example.org/r".to_owned(), source });
        assert_eq!(error.to_string(), "Could not fetch https://example.org/r: network is unreachable.");
    }
}

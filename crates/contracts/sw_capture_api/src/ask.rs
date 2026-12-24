//! Questions over the whole project (AI-36). They are those of eventfull's query crate: this contract names none of
//! them, so a question added there is asked here as it is.

use crate::READ_REPLY_MAX;
use ww_api::prelude::*;

/// Longest text that says why a question has no answer, in bytes.
pub const ASK_WHY_MAX: usize = 1024;

/// A JSON document as text. The MCP face shows and takes the document itself.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct JsonText<'i> {
    /// The document.
    pub json: MaxLen<&'i str, READ_REPLY_MAX>,
}

/// Why a question has no answer.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum AskError<'i> {
    /// The document is no question: `capture.questions` lists them with their arguments.
    NotAQuestion {
        /// What does not fit.
        why: MaxLen<&'i str, ASK_WHY_MAX>,
    },
    /// The project has no answer to it, such as for a track it does not hold.
    NoAnswer {
        /// Why, in a sentence. It may quote names from the project.
        why: MaxLen<&'i str, ASK_WHY_MAX>,
    },
    /// The answer is longer than [READ_REPLY_MAX] and has no list to cut: ask for fewer buckets, bins, peaks or bands,
    /// or for one run.
    TooLong,
    /// As many questions as a project answers at once are being answered: ask again.
    Busy,
}
ww_api::api_error!(AskError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(AskErrorOwned);

// By hand until shrink_wrap's MaxLen has Display (P2401#15dec-1455b); then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for AskErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotAQuestion { why } => write!(f, "not a question: {}", **why),
            Self::NoAnswer { why } => f.write_str(why),
            Self::TooLong => f.write_str("the answer is too long: ask for fewer buckets, bins, peaks or bands, or for one run"),
            Self::Busy => f.write_str("the project answers other questions now: ask again"),
            Self::Unknown(_) => f.write_str("no answer, for a reason this program does not know"),
        }
    }
}

//! Why a question has no answer.

use core::fmt;
use eventfull_query::QueryError;

/// Why a question has no answer.
#[derive(Debug)]
pub enum Refusal {
    /// The document is no question.
    NotAQuestion(serde_json::Error),
    /// The question has no answer in this project.
    Query(QueryError),
    /// The answer is longer than a reply and has no rows to leave out.
    TooLong,
    /// Even the shortest answer is over the limit its caller set.
    OverBytes {
        /// The bytes it needs.
        needed: usize,
    },
}

impl Refusal {
    /// The argument `name` does not read.
    pub(crate) fn argument(name: &'static str, why: impl Into<String>) -> Self {
        Self::Query(QueryError::Argument { name, why: why.into() })
    }

    /// What was asked for can not be given.
    pub(crate) fn nothing(why: impl Into<String>) -> Self {
        Self::Query(QueryError::Nothing(why.into()))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAQuestion(error) => error.fmt(f),
            Self::Query(error) => error.fmt(f),
            Self::TooLong => f.write_str("the answer is longer than a reply and has no rows to leave out"),
            Self::OverBytes { needed } => write!(f, "bytes: the shortest answer has {needed}"),
        }
    }
}

impl core::error::Error for Refusal {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::NotAQuestion(error) => Some(error),
            Self::Query(error) => Some(error),
            Self::TooLong | Self::OverBytes { .. } => None,
        }
    }
}

impl From<QueryError> for Refusal {
    fn from(error: QueryError) -> Self {
        Self::Query(error)
    }
}

impl From<serde_json::Error> for Refusal {
    fn from(error: serde_json::Error) -> Self {
        Self::NotAQuestion(error)
    }
}

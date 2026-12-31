//! The jobs: what the person asks, and how the state of the bench tells whether it was done.

mod asked;
mod known;
mod new;
mod outside;

use crate::Failed;
use crate::bench::Bench;
use core::pin::Pin;
use std::path::Path;

/// What a check looks at once the agent has ended.
pub struct After<'a> {
    /// The bench it worked on.
    pub bench: &'a Bench,
    /// Its last answer.
    pub answer: &'a str,
    /// The folder it started in.
    pub folder: &'a Path,
    /// The folder of `scopewright` and its worker, for the jobs outside.
    pub programs: &'a Path,
}

/// Looks whether a job was done; an error says what is missing.
pub type Check = for<'a> fn(&'a After<'a>) -> Pin<Box<dyn Future<Output = Result<(), Failed>> + Send + 'a>>;

/// What a true answer to a question says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// An agent can do it, by a command.
    Yes,
    /// Only a person can, by hand in the window.
    Hand,
    /// This version cannot.
    No,
}

impl Verdict {
    /// The word the reader of the answers uses for it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::Hand => "hand",
            Self::No => "no",
        }
    }
}

/// How a job is done and told done.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// One of the six jobs measured on 24 Dec 2026.
    Known(Check),
    /// A job over MCP added since.
    New(Check),
    /// A question whether the app can do something; the answer alone counts.
    Asked(Verdict),
    /// A job with the command line, without the server.
    Outside(Check),
}

impl Kind {
    /// Its name in the table.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Known(_) => "known",
            Self::New(_) => "new",
            Self::Asked(_) => "question",
            Self::Outside(_) => "outside",
        }
    }
}

/// One job.
#[derive(Debug, Clone, Copy)]
pub struct Job {
    /// Its name.
    pub name: &'static str,
    /// Its kind, with its check.
    pub kind: Kind,
    /// Whether the small run has it.
    pub is_small: bool,
    /// What the person asks.
    pub asks: &'static str,
}

/// All jobs, in the order of the table.
pub fn all() -> impl Iterator<Item = &'static Job> {
    known::JOBS.iter().chain(&new::JOBS).chain(&asked::JOBS).chain(&outside::JOBS)
}

/// An error that says `missing` unless `is_there`.
fn hold(is_there: bool, missing: impl Into<String>) -> Result<(), Failed> {
    if is_there { Ok(()) } else { Err(Failed::new(missing)) }
}

#[cfg(test)]
mod tests {
    use super::all;

    #[test]
    fn there_are_twenty_jobs_and_six_small_ones() {
        assert_eq!((all().count(), all().filter(|job| job.is_small).count()), (20, 6));
        for job in all().filter(|job| job.is_small) {
            assert!(all().filter(|other| other.name == job.name).count() == 1, "{} once", job.name);
        }
    }
}

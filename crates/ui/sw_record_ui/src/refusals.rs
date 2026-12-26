//! What the panel says of inputs that did not open for a recording: how many record, and each other one by its name with
//! why, in plain words.

use crate::inputs;
use crate::model::Shown;
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_capture_api::{RefusalOwned, RefusedSourceOwned};

/// What a command of the panel came to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Answer {
    /// All of it was done.
    Done,
    /// Some of the inputs asked for record, and those `refused` do not.
    Part {
        /// How many were asked for.
        asked: usize,
        /// Those that did not open.
        refused: Vec<RefusedSourceOwned>,
    },
    /// None of the inputs asked for opened.
    NoneOpened(Vec<RefusedSourceOwned>),
    /// It failed as a whole, with why.
    Failed(String),
}

impl From<Result<(), String>> for Answer {
    fn from(result: Result<(), String>) -> Self {
        result.map_or_else(Self::Failed, |()| Self::Done)
    }
}

/// The line for a recording of `asked` inputs that began without those `refused`.
pub(crate) fn partly(shown: Option<&Shown>, asked: usize, refused: &[RefusedSourceOwned]) -> String {
    let begun = asked.saturating_sub(refused.len());
    format!("Recording {begun} of {asked} inputs. {}", named(shown, refused))
}

/// The line for the command `what`, whose inputs were all `refused`.
pub(crate) fn none_opened(what: &str, shown: Option<&Shown>, refused: &[RefusedSourceOwned]) -> String {
    let none = if refused.len() > 1 { "no input opened. " } else { "" };
    format!("{what} failed: {none}{}", named(shown, refused))
}

/// The inputs `refused`, by their names: first those their device does not have, then each other one with why.
fn named(shown: Option<&Shown>, refused: &[RefusedSourceOwned]) -> String {
    let mut lacking: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut others = Vec::new();
    for one in refused {
        if one.why == RefusalOwned::NotOnDevice {
            lacking.entry(one.source.role.0.as_str()).or_default().push(name(shown, one));
        } else {
            others.push(format!("{}: {}", name(shown, one), one.why));
        }
    }
    let is_one = has_one_device(shown);
    let mut told: Vec<String> = lacking
        .iter()
        .map(|(role, names)| {
            let device = if is_one {
                "This device"
            } else {
                shown.map_or(*role, |shown| shown.called(role))
            };
            format!("{device} does not have: {}.", names.join(", "))
        })
        .collect();
    if !others.is_empty() {
        told.push(format!("Not opened: {}.", others.join("; ")));
    }
    told.join(" ")
}

/// What the row of the input `one` calls it; its path for one that is listed no more.
fn name<'a>(shown: Option<&'a Shown>, one: &'a RefusedSourceOwned) -> &'a str {
    let listed = shown.and_then(|shown| {
        let source = shown.sources.iter().find(|source| source.source == one.source)?;
        Some(inputs::short_name(shown, source))
    });
    listed.unwrap_or_else(|| one.source.path.as_str())
}

/// Whether one device alone is connected, which needs no name then.
fn has_one_device(shown: Option<&Shown>) -> bool {
    let sources = shown.map_or(&[][..], |shown| &shown.sources);
    let roles: BTreeSet<&str> = sources.iter().filter(|source| source.live).map(|source| source.source.role.0.as_str()).collect();
    roles.len() == 1
}

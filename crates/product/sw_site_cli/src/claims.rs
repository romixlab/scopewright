//! What the pages may say of a feature: no more than its file under `features/` does.
//!
//! An element names its claim in `data-claim="STATE ID ID..."`. The build takes the attribute out of the page and fails
//! when a feature is in another state. A text that says "works" outside such a claim fails too, so nobody can write one
//! that is never checked.

use crate::Problem;
use crate::html::{Piece, pieces};
use std::collections::BTreeMap;

/// The state of each feature as its file has it in `status:`, by id.
pub(crate) type States = BTreeMap<String, String>;

/// The attribute with a claim.
const ATTRIBUTE: &str = "data-claim";

/// A state a page may claim: its name in the attribute, the label a visitor reads, and the status a feature file has then.
struct Claimable {
    name: &'static str,
    label: &'static str,
    status: &'static str,
}

const WORKS: Claimable = Claimable { name: "works", label: "Works", status: "done" };

static CLAIMABLE: [Claimable; 4] = [
    WORKS,
    Claimable { name: "testing", label: "In testing", status: "testing" },
    Claimable { name: "young", label: "Young", status: "wip" },
    Claimable { name: "planned", label: "Planned", status: "planned" },
];

/// What a visitor reads for the state `name`; nothing for one that no page may claim, which the check refuses.
pub(crate) fn label(name: &str) -> &'static str {
    CLAIMABLE.iter().find(|state| state.name == name).map_or("", |state| state.label)
}

/// The id and the status in the front matter of a feature's file.
pub(crate) fn state_of(file: &str) -> Option<(String, String)> {
    let front = file.strip_prefix("---\n")?.split_once("\n---")?.0;
    let value = |key: &str| front.lines().find_map(|line| line.strip_prefix(key)).map(|value| value.trim().to_owned());
    Some((value("id:")?, value("status:")?))
}

/// What the page `html`, named `at`, claims and the feature files do not.
pub(crate) fn check(at: &str, html: &str, states: &States) -> Vec<Problem> {
    let found = match pieces(html) {
        Ok(found) => found,
        Err(what) => return vec![Problem::new(at, what)],
    };
    let mut problems = Vec::new();
    // The open elements, each with the state it claims.
    let mut open: Vec<(&str, Option<&str>)> = Vec::new();
    for piece in found {
        match piece {
            Piece::Open(tag) => {
                let claim = tag.get(ATTRIBUTE);
                problems.extend(claim.into_iter().flat_map(|claim| untrue(claim, states)).map(|what| Problem::new(at, what)));
                if !tag.is_alone {
                    open.push((tag.name, claim.and_then(|claim| claim.split_whitespace().next())));
                }
            }
            Piece::Close(name) => {
                let opened = open.pop().map(|(opened, _)| opened);
                problems.extend(wrongly_closed(opened, name).map(|what| Problem::new(at, what)));
            }
            Piece::Text(text) => {
                let claimed = open.iter().rev().find_map(|(_, claim)| *claim);
                problems.extend(unclaimed(text, claimed).map(|what| Problem::new(at, what)));
            }
        }
    }
    problems.extend(open.iter().map(|(name, _)| Problem::new(at, format!("<{name}> is not closed"))));
    problems
}

/// Why `</name>` may not close the element `opened`, which was opened last.
fn wrongly_closed(opened: Option<&str>, name: &str) -> Option<String> {
    match opened {
        Some(opened) if opened == name => None,
        Some(opened) => Some(format!("<{opened}> is closed by </{name}>")),
        None => Some(format!("</{name}> closes nothing")),
    }
}

/// Why `claim` is not true.
fn untrue(claim: &str, states: &States) -> Vec<String> {
    let mut words = claim.split_whitespace();
    let name = words.next().unwrap_or_default();
    let Some(state) = CLAIMABLE.iter().find(|state| state.name == name) else {
        return vec![format!(
            "{ATTRIBUTE}=\"{claim}\" starts with no state of works, testing, young and planned"
        )];
    };
    let ids: Vec<&str> = words.collect();
    if ids.is_empty() {
        return vec![format!("{ATTRIBUTE}=\"{claim}\" names no feature")];
    }
    let wrong = |id: &&str| match states.get(*id) {
        Some(status) if status == state.status => None,
        Some(status) => Some(format!("says \"{}\" of {id}, whose status is {status} and not {}", state.label, state.status)),
        None => Some(format!("claims {id}, which has no feature file")),
    };
    ids.iter().filter_map(wrong).collect()
}

/// Why `text` may not stand inside an element that claims `claimed`.
fn unclaimed(text: &str, claimed: Option<&str>) -> Option<String> {
    let is_label = |state: &&Claimable| text.trim().eq_ignore_ascii_case(state.label);
    let says_works = text.split(|c: char| !c.is_alphanumeric()).any(|word| word.eq_ignore_ascii_case(WORKS.label));
    let said = CLAIMABLE.iter().find(is_label).or(says_works.then_some(&WORKS))?;
    (claimed != Some(said.name)).then(|| {
        let text = text.trim();
        format!(
            "\"{text}\" stands outside an element with {ATTRIBUTE}=\"{} ID\", so no feature file backs it",
            said.name
        )
    })
}

/// The page without the claims, as a visitor gets it.
pub(crate) fn without_claims(html: &str) -> String {
    let start = format!(" {ATTRIBUTE}=\"");
    let mut parts = html.split(start.as_str());
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |page, part| page + part.split_once('"').map_or(part, |(_, rest)| rest))
}

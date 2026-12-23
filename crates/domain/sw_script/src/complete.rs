//! What may follow at a place of a text.

use crate::table::{ANY_INDEX, CommandKind, Table};
use std::collections::BTreeSet;
use sw_script_api::TextPlace;

/// Most completions offered at once.
pub const COMPLETIONS_MAX: usize = 64;

/// One thing that may be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The name, which replaces the part of a name before the place.
    pub name: String,
    /// What it is; `None` for an area.
    pub kind: Option<CommandKind>,
    /// Its docs' first line.
    pub summary: String,
}

/// The path that ends at `at` in `text`, such as `session.history.un`.
#[must_use]
pub fn path_before(text: &str, at: TextPlace) -> &str {
    let zero_based = |from_one: u32| usize::try_from(from_one).unwrap_or(usize::MAX).saturating_sub(1);
    let line = text.lines().nth(zero_based(at.line)).unwrap_or_default();
    let end = line.char_indices().nth(zero_based(at.column)).map_or(line.len(), |(at, _)| at);
    let before = &line[..end];
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '[' | ']');
    before
        .rfind(|c: char| !is_path(c))
        .map_or(before, |last| before[last..].trim_start_matches(|c: char| !is_path(c)))
}

/// What may follow at `at` in `text`: the next names below the path there, by name.
#[must_use]
pub fn complete(text: &str, at: TextPlace, table: &Table) -> Vec<Completion> {
    let path = path_before(text, at);
    let (area, begun) = path.rsplit_once('.').map_or(("", path), |(area, begun)| (area, begun));
    let area = with_stars(area);
    let prefix = if area.is_empty() {
        begun.to_owned()
    } else {
        format!("{area}.{begun}")
    };
    let from = prefix.len() - begun.len();
    let mut names = BTreeSet::new();
    let mut found = Vec::new();
    for command in table.starts(&prefix) {
        let rest = &command.path[from..];
        let (name, is_area) = rest.split_once('.').map_or((rest, false), |(name, _)| (name, true));
        let name = name.trim_end_matches(ANY_INDEX);
        if !names.insert(name.to_owned()) {
            continue;
        }
        let (kind, summary) = if is_area {
            (None, String::new())
        } else {
            (Some(command.kind), command.summary().to_owned())
        };
        found.push(Completion { name: name.to_owned(), kind, summary });
        if found.len() == COMPLETIONS_MAX {
            break;
        }
    }
    found
}

/// `path` with [ANY_INDEX] for each index.
fn with_stars(path: &str) -> String {
    let mut stars = String::with_capacity(path.len());
    let mut in_index = false;
    for c in path.chars() {
        match c {
            '[' => {
                in_index = true;
                stars.push_str(ANY_INDEX);
            }
            ']' => in_index = false,
            c if !in_index => stars.push(c),
            _ => {}
        }
    }
    stars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_completed_level_by_level() {
        let table = crate::fake_table();
        let place = |line, column| TextPlace { line, column };
        let names = |text: &str, at| complete(text, at, &table).into_iter().map(|found| found.name).collect::<Vec<_>>();
        assert!(names("ses", place(1, 4)).contains(&"session".to_owned()));
        let undo = names("let a = 1;\nlet b = session.history.und", place(2, 28));
        assert_eq!(undo, ["undo"], "only what starts so");
        assert!(names("nothing.", place(1, 9)).is_empty());
    }
}

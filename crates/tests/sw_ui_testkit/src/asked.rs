//! Which commands of `sw_api` the sources of a crate call that a person is asked about (DEV-27). A crate that runs them without
//! a question holds the list with a test, each with the button or the dialog that names what it does.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use sw_actors::{PERSON_ASKED, counted_for};
use sw_api::sw_api_types::ActorKind;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};

/// Where a source file's own tests begin: what comes after is no code of the app.
const TESTS: &str = "#[cfg(test)]\nmod tests";

/// A call in a source file of a command that a person is asked about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AskedCall {
    /// The file, from the crate's `src`, with `/` between its parts.
    pub file: String,
    /// The command, without its area.
    pub command: String,
}

impl AskedCall {
    /// The call of `command` in `file`.
    #[must_use]
    pub fn new(file: &str, command: &str) -> Self {
        Self { file: file.to_owned(), command: command.to_owned() }
    }
}

/// The calls in the sources under `src` of commands that a person is asked about, sorted, each once in a file. A call on an
/// area that the code holds in a variable counts for every area that has a command of this name.
///
/// # Errors
///
/// A file could not be read.
pub fn asked_calls(src: &Path) -> std::io::Result<Vec<AskedCall>> {
    let commands = asked_commands(&sw_commands::api());
    let mut calls = BTreeSet::new();
    for file in sources(src)? {
        let text = own_code(&std::fs::read_to_string(&file)?);
        let name = file.strip_prefix(src).unwrap_or(&file).components();
        let name = name.map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        calls.extend(calls_in(&text, &commands).map(|command| AskedCall::new(&name, command)));
    }
    Ok(calls.into_iter().collect())
}

/// The files under `src` that call an item of a device by its path, sorted: what such a call does the device alone declares.
///
/// # Errors
///
/// A file could not be read.
pub fn device_calls(src: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for file in sources(src)? {
        let text = own_code(&std::fs::read_to_string(&file)?);
        if ["sw_tree::", "ByPath", ".devices("].iter().any(|word| text.contains(word)) {
            found.push(file);
        }
    }
    found.sort();
    Ok(found)
}

/// The source files under `folder`.
fn sources(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut folders, mut files) = (vec![folder.to_owned()], Vec::new());
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    Ok(files)
}

/// `text` up to its tests, without comments and white space.
fn own_code(text: &str) -> String {
    let code = text.split(TESTS).next().unwrap_or_default();
    let lines = code.lines().filter(|line| !line.trim_start().starts_with("//"));
    lines.flat_map(str::chars).filter(|char| !char.is_whitespace()).collect()
}

/// The commands a person is asked about: their area and their name.
fn asked_commands(api: &ApiBundleOwned) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    add(&api.root, "", api, &mut found);
    found
}

/// Adds to `found` those of `level`, the area `area`, and of the areas below it.
fn add(level: &ApiLevelOwned, area: &str, api: &ApiBundleOwned, found: &mut BTreeSet<(String, String)>) {
    for item in &level.items {
        if matches!(item.kind, ApiItemKindOwned::Trait { .. }) {
            // the devices hold no commands of the app
            if let Ok(below) = item.get_as_level(api) {
                add(below, &item.ident, api, found);
            }
        } else if counted_for(ActorKind::Person, item.effects()).bits() & PERSON_ASKED.bits() != 0 {
            found.insert((area.to_owned(), item.ident.clone()));
        }
    }
}

/// The commands of `commands` that `code` calls, each as often as it does.
fn calls_in<'a>(code: &'a str, commands: &'a BTreeSet<(String, String)>) -> impl Iterator<Item = &'a str> {
    code.match_indices('(').filter_map(move |(at, _)| {
        let (before, rest) = (code.get(..at)?, code.get(at..)?.strip_prefix('(')?);
        let first = rest.split([',', ')']).next()?;
        // a command takes the context first: `&cx`, `cx`, `&api.cx()`
        if !(first == "cx" || first == "&cx" || first.ends_with(".cx(")) {
            return None;
        }
        let (on, name) = before.rsplit_once('.')?;
        let area = on.strip_suffix("()").and_then(|on| on.rsplit_once('.')).map(|(_, area)| area);
        let is_it = |(of, command): &&(String, String)| command == name && area.is_none_or(|area| area == of);
        commands.iter().find(is_it).map(|(_, command)| command.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(code: &str) -> Vec<String> {
        let commands = asked_commands(&sw_commands::api());
        calls_in(&own_code(code), &commands).map(str::to_owned).collect()
    }

    #[test]
    fn a_call_is_found_by_its_area_and_its_name() {
        assert_eq!(found("api.session().keep_rules()\n    .set(&cx, track, rule).await"), ["set"]);
        assert_eq!(found("api.session().project().discard_and_close(&api.cx()).await"), ["discard_and_close"]);
        assert_eq!(found("let rules = api.session().keep_rules();\nrules.set(cx, track, rule).await"), ["set"]);
        assert!(found("api.session().lane_filters().set(&cx, track, text).await").is_empty(), "another area's set");
        assert!(found("style.set(1)").is_empty(), "no command");
        assert!(found("// api.session().keep_rules().set(&cx, track, rule)").is_empty(), "a comment");
        assert!(found("#[cfg(test)]\nmod tests { fn a() { api.session().keep_rules().set(&cx, track, rule) } }").is_empty());
    }
}

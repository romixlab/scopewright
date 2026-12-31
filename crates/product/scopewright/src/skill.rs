//! The skill for agents in `skills/scopewright` (AI-46) against the program: its command lines parse, the guide has what
//! they ask it for, and its examples are the files of `examples/`, which other tests run.
//!
//! `UPDATE_SNAPSHOTS=1 cargo nextest run -p scopewright -E 'test(skill::)'` writes the examples into the texts.

use crate::cli::{Cli, Command};
use clap::Parser as _;
use clap::error::ErrorKind;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vc_skill::{Examples, Mode, Texts};

/// Most bytes of `SKILL.md`, which an agent reads whole.
const SKILL_BYTES_MAX: usize = 4_000;
/// Most bytes of a reference, which an agent reads for one kind of work.
const REFERENCE_BYTES_MAX: usize = 8_000;
/// Most characters of the name and the description, which every session of an agent pays for.
const DESCRIPTION_CHARS_MAX: usize = 500;
/// The requests that should open the skill, and as many that should not.
const REQUESTS: usize = 10;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{} is read: {error}", path.display()))
}

/// The texts of the skill with their paths, `SKILL.md` first.
fn texts() -> Vec<(PathBuf, String)> {
    let folder = root().join("skills/scopewright");
    let references = std::fs::read_dir(folder.join("references")).expect("the references are listed");
    let mut paths: Vec<PathBuf> = references.map(|entry| entry.expect("an entry is read").path()).collect();
    paths.sort();
    paths.insert(0, folder.join("SKILL.md"));
    paths.into_iter().map(|path| (path.clone(), read(&path))).collect()
}

/// The lines of the `sh` blocks of `text`.
fn shell_lines(text: &str) -> Vec<&str> {
    let mut is_shell = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.starts_with("```") {
            is_shell = line == "```sh";
        } else if is_shell {
            lines.push(line);
        }
    }
    lines
}

/// The words of a command line as a shell splits it: `"` holds words together, and ` #` starts a comment.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    for (part, text) in line.split('"').enumerate() {
        if part % 2 == 1 {
            words.push(text.to_owned());
            continue;
        }
        let (text, is_cut) = text.find(" #").map_or((text, false), |at| (&text[..at], true));
        words.extend(text.split_whitespace().map(str::to_owned));
        if is_cut {
            break;
        }
    }
    words
}

/// The command lines of the program in `text`, as words.
fn command_lines(text: &str) -> Vec<Vec<String>> {
    let lines = shell_lines(text).into_iter().map(words);
    lines.filter(|words| words.first().is_some_and(|word| word == "scopewright")).collect()
}

/// The value of `key` in the front matter of `text`.
fn front<'a>(text: &'a str, key: &str) -> &'a str {
    let head = text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")).expect("a front matter").0;
    let value = head.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(": "));
    value.unwrap_or_else(|| panic!("no `{key}` in the front matter"))
}

#[test]
fn words_are_split_as_a_shell_does() {
    assert_eq!(
        words(r#"scopewright guide --find "a b"  # what "it" does"#),
        ["scopewright", "guide", "--find", "a b"]
    );
}

#[test]
fn the_texts_show_the_examples_and_keep_their_sizes() {
    let mode = if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        Mode::Write
    } else {
        Mode::Check
    };
    let texts = Texts::in_repo(root())
        .texts_in("skills")
        .source(Examples::at("examples"))
        .bytes_max("SKILL.md", SKILL_BYTES_MAX)
        .bytes_max("references", REFERENCE_BYTES_MAX)
        .written_by("UPDATE_SNAPSHOTS=1 cargo nextest run -p scopewright -E 'test(skill::)'");
    if let Err(error) = texts.run(mode) {
        panic!("{error}");
    }
}

#[test]
fn the_name_and_the_description_are_short() {
    let (_, text) = texts().remove(0);
    let (name, description) = (front(&text, "name"), front(&text, "description"));
    assert_eq!(name, "scopewright", "the folder's name");
    let chars = name.chars().count() + description.chars().count();
    assert!(chars <= DESCRIPTION_CHARS_MAX, "{chars} characters, at most {DESCRIPTION_CHARS_MAX}");
}

#[test]
fn every_command_line_parses() {
    for (path, text) in texts() {
        let lines = command_lines(&text);
        assert!(!lines.is_empty() || path.ends_with("python.md"), "{} has no command line", path.display());
        for line in lines {
            match Cli::try_parse_from(&line) {
                Ok(_) => {}
                Err(told) if told.kind() == ErrorKind::DisplayVersion => {}
                // the program gives clap its version when it starts, the definitions alone have none
                Err(_) if line == ["scopewright", "--version"] => {}
                Err(error) => panic!("{}: `{}`: {error}", path.display(), line.join(" ")),
            }
        }
    }
}

#[test]
fn the_guide_answers_what_the_texts_ask_it() {
    let mut asked = BTreeSet::new();
    for line in texts().iter().flat_map(|(_, text)| command_lines(text)) {
        let Ok(Cli { command: Some(Command::Guide(args)), .. }) = Cli::try_parse_from(&line) else {
            continue;
        };
        let mut out = Vec::new();
        if let Err(error) = crate::guide_cli::run(&args, &mut out) {
            panic!("`{}`: {error}", line.join(" "));
        }
        assert!(!out.is_empty(), "`{}` printed nothing", line.join(" "));
        asked.insert(line.join(" "));
    }
    assert!(asked.contains("scopewright guide"), "the skill sends an agent to the guide: {asked:?}");
}

/// The requests a person might type, for the measure of the description: an agent's run on each is no part of `just test`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Requests {
    opens: Vec<String>,
    stays_closed: Vec<String>,
}

#[test]
fn the_requests_for_the_description_are_as_many_of_each() {
    let text = read(&root().join("crates/product/scopewright/tests/fixtures/skill_requests.json"));
    let Requests { opens, stays_closed } = serde_json::from_str(&text).expect("the requests are read");
    assert_eq!((opens.len(), stays_closed.len()), (REQUESTS, REQUESTS), "of each kind");
    let all: BTreeSet<&String> = opens.iter().chain(&stays_closed).collect();
    assert_eq!(all.len(), 2 * REQUESTS, "none is there twice");
}

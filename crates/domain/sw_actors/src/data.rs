//! When an actor asks the person before it acts on what a project keeps beside its recordings (DATA-9).
//!
//! [asks] decides by the person's setting, and [question] says in words what is asked. An agent on another PC is ruled as
//! one on this PC (AI-32). The gate gives them all they need by value: nothing here takes a lock or reads an entry.

use sw_api_types::{ActorKind, DataRoot, is_hidden};

/// Before which acts on data an agent asks: the person's setting `agents.data_asks`, none by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DataRules {
    /// Before it removes or replaces something a person put in.
    pub remove: bool,
    /// Before it writes a file or a table to disk or to This PC.
    pub take_out: bool,
    /// Before it reads the content of a file.
    pub read_file: bool,
}

/// Where a call takes a text or a file from: `data.import`, `data.preview_import` and `data.open`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DataFrom {
    /// The call does not say, or its arguments cannot be read: it counts as [Self::Disk].
    #[default]
    Unknown,
    /// A file on this PC, by its path.
    Disk,
    /// A file kept in the project.
    Kept,
    /// The call carries the text itself: no file is read.
    Text,
    /// What it names is no file: a table, a script.
    NoFile,
}

/// A call of the area `data` as the gate knows it before it runs.
#[derive(Debug, Clone, Copy)]
pub struct DataCall<'a> {
    /// Its name: `remove` for `data.remove`.
    pub command: &'a str,
    /// Who put in the entries it removes or replaces, each kind once, as [makers] gives them; empty when it takes nothing's
    /// place. An entry whose maker is not known counts as a person's. A file on disk is no entry.
    pub made_by: &'a [ActorKind],
    /// Where an import or `open` reads; no other command looks at it.
    pub from: DataFrom,
}

/// Why a call asks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataReason {
    /// It removes or replaces what a person put in.
    RemovesAPersons,
    /// It writes to disk or to This PC.
    TakesOut,
    /// It reads the content of a file.
    ReadsAFile,
}

/// What a command does that a rule looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Nothing: it reads what is no file, adds what takes nothing's place, or moves what is shown.
    Plain,
    /// It may take the place of an entry, or remove it.
    Replaces,
    /// It answers the content of a file.
    ReadsAFile,
    /// It puts what [DataFrom] says on the screen, of which any agent may take a picture.
    Shows,
    /// It reads what [DataFrom] says, and may take the place of an entry.
    TakesIn,
    /// It writes on this PC, and may take the place of an entry kept there.
    TakesOut,
}

/// Every command of `data` and what it does. A new one is ruled as doing everything until it stands here.
const COMMANDS: [(&str, Act); 49] = [
    ("list", Act::Plain),
    ("describe", Act::Plain),
    ("rows", Act::Plain),
    ("cells", Act::Plain),
    ("read_file", Act::ReadsAFile),
    ("search_files", Act::ReadsAFile),
    // The search it reads from has asked.
    ("found_in_files", Act::Plain),
    ("create", Act::Replaces),
    ("create_whole", Act::Replaces),
    ("append", Act::Plain),
    ("finish", Act::Plain),
    ("put_file", Act::Replaces),
    ("set", Act::Replaces),
    ("remove", Act::Replaces),
    ("derive", Act::Replaces),
    ("preview_import", Act::TakesIn),
    ("import", Act::TakesIn),
    ("open", Act::Shows),
    ("plot", Act::Plain),
    ("versions", Act::Plain),
    ("go_back", Act::Replaces),
    ("take_out", Act::TakesOut),
    ("keep_on_pc", Act::TakesOut),
    ("take_from_pc", Act::Replaces),
    ("bring_in_old", Act::Replaces),
    ("places", Act::Plain),
    // It only notes the path it names.
    ("attach", Act::Plain),
    // It gives back a name, no path; the policy asks before it as before `attach`.
    ("detach", Act::Plain),
    ("settings", Act::Plain),
    ("set_setting", Act::Replaces),
    ("steps.list", Act::Plain),
    ("steps.readers", Act::Plain),
    ("steps.settings", Act::Plain),
    ("steps.try_step", Act::Plain),
    ("steps.tried", Act::Plain),
    ("recipes.get", Act::Plain),
    ("recipes.put", Act::Replaces),
    ("recipes.try_recipe", Act::Plain),
    ("recipes.run", Act::Replaces),
    ("recipes.run_each", Act::Replaces),
    ("recipes.tried", Act::Plain),
    ("importers", Act::Plain),
    ("module_entries", Act::Plain),
    // It is told no name and reads no entry; the gate asks by what its module does.
    ("call_module", Act::Plain),
    ("module_called", Act::Plain),
    ("recipes.made", Act::Plain),
    // A person alone may call it: the gate refuses everyone else.
    ("open_outside", Act::Plain),
    ("rename_on_pc", Act::Plain),
    ("remove_on_pc", Act::Plain),
];

/// What `command` does; `None` for one nobody decided on.
fn act_of(command: &str) -> Option<Act> {
    COMMANDS.iter().find(|(name, _)| *name == command).map(|(_, act)| *act)
}

/// Whether the rules here know `command` of the area `data`. A test holds the contract's commands to it.
#[must_use]
pub fn is_decided(command: &str) -> bool {
    act_of(command).is_some()
}

/// Why `call` of an actor of `kind` asks the person first under `rules`; `None` lets it go on to the policy.
///
/// A person is never asked. A tool, and so a script, is ruled as an agent is. A call with several reasons names the first
/// of [DataReason]. A command the rules do not know does all three.
///
/// `data.found_in_files` never asks, as `data.search_files` did: so the search must answer to the caller alone that
/// started it. `data.open_outside` asks nothing either: the gate refuses it to everyone but a person. Each part of a file
/// is a read of its own. A file opened in a tile counts as read, as a picture of the screen shows it; one the person opened
/// is seen there without a question. A file taken out can be read there by a program these rules do not reach.
#[must_use]
pub fn asks(call: DataCall<'_>, rules: DataRules, kind: ActorKind) -> Option<DataReason> {
    if kind == ActorKind::Person {
        return None;
    }
    let ruled = [
        (rules.remove, DataReason::RemovesAPersons),
        (rules.take_out, DataReason::TakesOut),
        (rules.read_file, DataReason::ReadsAFile),
    ];
    ruled.into_iter().find_map(|(is_on, reason)| (is_on && gives(call, reason)).then_some(reason))
}

/// Whether `call` does what `reason` names. One that nobody decided on does.
fn gives(call: DataCall<'_>, reason: DataReason) -> bool {
    let Some(act) = act_of(call.command) else {
        return true;
    };
    match reason {
        DataReason::RemovesAPersons => {
            matches!(act, Act::Replaces | Act::TakesIn | Act::TakesOut) && call.made_by.contains(&ActorKind::Person)
        }
        DataReason::TakesOut => act == Act::TakesOut,
        DataReason::ReadsAFile => reads(act, call.from),
    }
}

/// Whether a command that does `act` reads a file, or shows one, where it takes it `from` there.
fn reads(act: Act, from: DataFrom) -> bool {
    match act {
        Act::ReadsAFile => true,
        Act::TakesIn | Act::Shows => !matches!(from, DataFrom::Text | DataFrom::NoFile),
        _ => false,
    }
}

/// Whether the setting decides about `command` in the place of the built-in policy, which asks before every call that
/// persists: when [asks] has no reason, the call needs no question for that.
#[must_use]
pub fn is_settled(command: &str) -> bool {
    act_of(command) == Some(Act::TakesOut)
}

/// The kinds of those who made some entries, each once, for [DataCall::made_by]: a maker that is not known is `None`, and
/// counts as a person.
#[must_use]
pub fn makers(of: impl IntoIterator<Item = Option<ActorKind>>) -> Vec<ActorKind> {
    let mut kinds = Vec::new();
    for maker in of {
        let kind = maker.unwrap_or(ActorKind::Person);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

/// Most characters of an entry's name a question shows; a longer one loses its middle, so its ending stays.
const NAME_SHOWN_MAX: usize = 64;

/// What the person is asked for `reason`, to stand after the name of who asks: `wants to remove efficiency, which you put
/// in`. `command` is the call's name, `remove` for `data.remove`.
///
/// `entries` are the paths the reason is about: for [DataReason::RemovesAPersons] those a person put in. The first is
/// named and the others are counted, as the question shows the whole call beside this text. A name comes from a stranger: it
/// stands in quotes, and what would not show in it or end them is written out.
#[must_use]
pub fn question(reason: DataReason, command: &str, entries: &[&str]) -> String {
    let names = named(entries);
    match (reason, command) {
        (DataReason::RemovesAPersons, "remove") => format!("wants to remove {names}, which you put in"),
        (DataReason::RemovesAPersons, "set") => format!("wants to change {names}, which you put in"),
        (DataReason::RemovesAPersons, "go_back") => format!("wants to put an older version in the place of {names}, which you put in"),
        (DataReason::RemovesAPersons, _) => format!("wants to replace {names}, which you put in"),
        (DataReason::TakesOut, "keep_on_pc") => format!("wants to keep {names} on this PC, for every project"),
        (DataReason::TakesOut, _) => format!("wants to write {names} to this PC's disk"),
        (DataReason::ReadsAFile, "search_files") if entries.is_empty() => "wants to search the text of every file".to_owned(),
        (DataReason::ReadsAFile, "search_files") => format!("wants to search the text of the files in {names}"),
        (DataReason::ReadsAFile, _) => format!("wants to read the file {names}"),
    }
}

/// What a call that removes `entries` asks, whoever put them in, to stand after the name of who asks.
#[must_use]
pub fn removes(entries: &[&str]) -> String {
    format!("wants to remove {}", named(entries))
}

/// What a call asks that replaces the result of a recipe at `entry` with the tables `beside` it, one of which a person put in
/// or changed. The call does not show those, so this names them.
#[must_use]
pub fn replaces_result(entry: &str, beside: &[&str]) -> String {
    let (entry, beside) = (legible(entry), first_of(beside));
    format!("wants to replace {entry} and what was made with it, {beside}: you put in or changed at least one of them")
}

/// What a run of a recipe on many tables asks, to stand after the name of who asks: the places of `entries` are taken.
#[must_use]
pub fn replaces_each(entries: &[&str]) -> String {
    format!("wants to replace {}: you put in or changed at least one of them", first_of(entries))
}

/// What a call asks that deletes `count` files taken off the timeline, which take `size`, to stand after the name of who
/// asks; `names` are those known, the largest first.
#[must_use]
pub fn deletes_files((count, size): (usize, &str), names: &[&str]) -> String {
    let files = if count == 1 { "1 file" } else { &format!("{count} files") };
    let unnamed = match (count.saturating_sub(names.len()), names) {
        (0, _) => String::new(),
        (all, []) => format!("{all} without a name"),
        (some, _) => format!(", {some} without a name"),
    };
    let names = if names.is_empty() { String::new() } else { first_of(names) };
    format!("wants to delete {files} taken off the timeline for good ({size}): {names}{unnamed}. No undo brings them back")
}

/// The first of `entries` by their names, and how many more there are.
fn first_of(entries: &[&str]) -> String {
    let shown: Vec<String> = entries.iter().take(BESIDE_SHOWN_MAX).map(|path| legible(path)).collect();
    let more = match entries.len() - shown.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    shown.join(", ") + &more
}

/// Most tables of a run that a question names; it counts the others.
const BESIDE_SHOWN_MAX: usize = 8;

/// What a call that puts a file at `entry` asks, to stand after the name of who asks.
#[must_use]
pub fn takes_in(entry: &str) -> String {
    format!("wants to put in {}", legible(entry))
}

/// The first of `entries` by its name, and how many more there are.
fn named(entries: &[&str]) -> String {
    match entries {
        [] => "an entry it does not name".to_owned(),
        [one] => legible(one),
        [first, others @ ..] => format!("{} and {} more", legible(first), others.len()),
    }
}

/// `text` in quotes on one line, with what would not show in it or end them written out.
#[must_use]
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", written_out(text.chars()))
}

/// The path of an entry without its root, or another path whole, in quotes on one line.
fn legible(path: &str) -> String {
    let name = DataRoot::split(path).map_or(path, |(_, name)| name);
    let count = name.chars().count();
    if count <= NAME_SHOWN_MAX {
        return quoted(name);
    }
    // One place goes to the mark of what is left out.
    let start = NAME_SHOWN_MAX / 2;
    let end = NAME_SHOWN_MAX - start - 1;
    let (head, tail) = (name.chars().take(start), name.chars().skip(count - end));
    format!("\"{}…{}\"", written_out(head), written_out(tail))
}

/// `text` with the number of each character that does not show, or that changes how what stands around it reads, as a quote
/// does.
fn written_out(text: impl Iterator<Item = char>) -> String {
    let mut out = String::new();
    for c in text {
        if c != ' ' && (c == '"' || c.is_control() || c.is_whitespace() || is_hidden(c)) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::deletes_files;

    #[test]
    fn a_deletion_names_the_files_and_counts_those_without_a_name() {
        assert_eq!(
            deletes_files((1, "2.0 MiB"), &["door.wav"]),
            "wants to delete 1 file taken off the timeline for good (2.0 MiB): \"door.wav\". No undo brings them back"
        );
        assert!(deletes_files((3, "2.0 MiB"), &["a.wav", "b.wav"]).contains("(2.0 MiB): \"a.wav\", \"b.wav\", 1 without a name. "));
        assert!(deletes_files((2, "2.0 MiB"), &[]).contains("(2.0 MiB): 2 without a name. "));
    }
}

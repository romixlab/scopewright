//! When an actor asks the person before it acts on what a project keeps beside its recordings (DATA-9).
//!
//! [asks] decides by the person's setting, [refused_far] what a caller on another PC may never do, and [question] says
//! in words what is asked. The gate gives them all they need by value: nothing here takes a lock or reads an entry.

use core::fmt;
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

/// Why a caller on another PC may not make a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FarRefusal {
    /// It names a path of this PC.
    NamesAPath,
    /// It writes a file on this PC.
    WritesHere,
    /// It starts a program of this PC.
    StartsAProgram,
    /// The command is newer than the rules here.
    Undecided,
}

impl fmt::Display for FarRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NamesAPath => "the call names a path of this PC, and an agent on another PC may name none",
            Self::WritesHere => "the call writes a file on this PC, and an agent on another PC may write none",
            Self::StartsAProgram => "the call starts a program of this PC, which only a person here may do",
            Self::Undecided => "this version does not say whether an agent on another PC may make the call",
        })
    }
}

impl core::error::Error for FarRefusal {}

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
    /// It names a path of this PC, which it only notes.
    NamesAPath,
    /// A person alone may call it: the gate refuses everyone else.
    PersonsAlone,
}

/// Every command of `data` and what it does. A new one is ruled as doing everything until it stands here.
const COMMANDS: [(&str, Act); 40] = [
    ("list", Act::Plain),
    ("describe", Act::Plain),
    ("rows", Act::Plain),
    ("cells", Act::Plain),
    ("read_file", Act::ReadsAFile),
    ("search_files", Act::ReadsAFile),
    // The search it reads from has asked.
    ("found_in_files", Act::Plain),
    ("create", Act::Replaces),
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
    ("attach", Act::NamesAPath),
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
    ("recipes.tried", Act::Plain),
    ("recipes.made", Act::Plain),
];

/// The command a person alone may call.
const PERSONS: &str = "open_outside";

/// What `command` does; `None` for one nobody decided on.
fn act_of(command: &str) -> Option<Act> {
    if command == PERSONS {
        return Some(Act::PersonsAlone);
    }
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

/// Why an agent on another PC, or a script of one, may not make `call`, whatever the rules and the policy say; `None` for
/// one that names no path of this PC and writes no file here.
#[must_use]
pub fn refused_far(call: DataCall<'_>) -> Option<FarRefusal> {
    match act_of(call.command) {
        Some(Act::TakesOut) => Some(FarRefusal::WritesHere),
        Some(Act::NamesAPath) => Some(FarRefusal::NamesAPath),
        Some(Act::TakesIn) => matches!(call.from, DataFrom::Unknown | DataFrom::Disk).then_some(FarRefusal::NamesAPath),
        Some(Act::PersonsAlone) => Some(FarRefusal::StartsAProgram),
        Some(Act::Plain | Act::Replaces | Act::ReadsAFile | Act::Shows) => None,
        None => Some(FarRefusal::Undecided),
    }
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
/// named and the others are counted, as the question shows the whole call beside this text. A name comes from a stranger:
/// what would not show in it is written out.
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

/// The first of `entries` by its name, and how many more there are.
fn named(entries: &[&str]) -> String {
    match entries {
        [] => "an entry it does not name".to_owned(),
        [one] => legible(one),
        [first, others @ ..] => format!("{} and {} more", legible(first), others.len()),
    }
}

/// The path of an entry without its root, or another path whole, on one line.
fn legible(path: &str) -> String {
    let name = DataRoot::split(path).map_or(path, |(_, name)| name);
    let count = name.chars().count();
    if count <= NAME_SHOWN_MAX {
        return written_out(name.chars());
    }
    // One place goes to the mark of what is left out.
    let start = NAME_SHOWN_MAX / 2;
    let end = NAME_SHOWN_MAX - start - 1;
    let (head, tail) = (name.chars().take(start), name.chars().skip(count - end));
    format!("{}…{}", written_out(head), written_out(tail))
}

/// `text` with the number of each character that does not show, or that changes how what stands around it reads.
fn written_out(text: impl Iterator<Item = char>) -> String {
    let mut out = String::new();
    for c in text {
        if c != ' ' && (c.is_control() || c.is_whitespace() || is_hidden(c)) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

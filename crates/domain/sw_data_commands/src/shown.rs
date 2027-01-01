//! What a question about data shows the person (DATA-9), and that their yes counts for that alone.
//!
//! The gate leaves the mark of what lay there as it asked. The command looks for a leave with the mark of what lies there now:
//! what changed in between runs on no yes.

use crate::asks::{self, KEEPING_EXPORTS, OnData, REMOVING, TAKING_OUT};
use crate::calls::{self, CALLING};
use crate::filled::{Reply, TABLE_TASK};
use crate::host::{DataHost, DataSession};
use serde_json::Value;
use std::sync::Arc;
use sw_actors::DataReason;
use sw_api_types::{ActorInfoOwned, ActorKind};
use sw_calls::{Args, Binding, BindingKey};
use sw_capture::eventfull_store::Store;
use sw_data::files::{Giver, Leave, PartSize, Room, Weighed};
#[cfg(not(target_arch = "wasm32"))]
use sw_data::seen::TakingOut;
use sw_data::seen::{Coming, Each, Let, Lying, Mark, outermost, told};
use sw_data_api::{DataError, NewPartOwned, PathError};
use sw_scripts::ScriptedSession;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::CallError;
use ww_si::Bytes;

/// The command that puts a file into the project, part by part.
pub const PUTTING: &str = "data.put_file";
/// Takes a file on disk in, which may be as large.
pub const IMPORTING: &str = "data.import";
/// Changes what is said of an entry, or its path.
pub(crate) const SETTING: &str = "data.set";
/// Makes a table or a grid.
pub(crate) const CREATING: &str = "data.create";
/// Makes one with all its cells.
pub(crate) const CREATING_WHOLE: &str = "data.create_whole";
/// Makes a table from a span of a track.
pub(crate) const DERIVING: &str = "data.derive";
/// Puts an older version in the place of the one there.
pub(crate) const GOING_BACK: &str = "data.go_back";
/// Sets a setting of the project, or takes it out.
pub(crate) const CHANGING_A_SETTING: &str = "data.set_setting";
/// Keeps a recipe.
pub(crate) const KEEPING_A_RECIPE: &str = "data.recipes.put";
/// Runs one and keeps what it made.
pub(crate) const RUNNING_A_RECIPE: &str = "data.recipes.run";
/// Runs one on many tables and keeps a summary of them.
pub(crate) const RUNNING_ON_EACH: &str = "data.recipes.run_each";
/// Copies entries to this PC.
pub(crate) const KEEPING_ON_PC: &str = "data.keep_on_pc";
/// Copies entries of this PC, or of a place attached, into the project.
pub(crate) const TAKING_FROM_PC: &str = "data.take_from_pc";
/// Those that look for what let them run.
const LOOKED_AT: [&str; 16] = [
    KEEPING_ON_PC,
    TAKING_FROM_PC,
    KEEPING_EXPORTS,
    CHANGING_A_SETTING,
    TAKING_OUT,
    REMOVING,
    PUTTING,
    IMPORTING,
    SETTING,
    CREATING,
    CREATING_WHOLE,
    DERIVING,
    GOING_BACK,
    KEEPING_A_RECIPE,
    RUNNING_A_RECIPE,
    RUNNING_ON_EACH,
];

/// What the gate shows of a call on data, and what it leaves for its command.
#[derive(Debug, Default)]
pub struct Shown {
    /// The state the call was let run on; empty for a person's, and for one that looks at none.
    pub mark: Vec<u8>,
    /// What the call asks in words, where it asks.
    pub says: String,
}

impl Shown {
    /// Of the call at `path` of the caller of `cx` with `args`, ruled as `on_data` and writing the files `instructions`.
    pub fn of(
        process: &impl DataHost,
        cx: &CallContext,
        (path, args): (&str, &Args<'_>),
        (on_data, instructions): (OnData, &[String]),
    ) -> Self {
        if path == CALLING {
            return calls::shown(process, args, process.is_person(connection(cx)));
        }
        let setting = (path == KEEPING_EXPORTS).then_some("set_setting");
        let Some(command) = path.strip_prefix("data.").or(setting) else {
            return Self::default();
        };
        let is_looked_at = LOOKED_AT.contains(&path) || matches!(on_data, OnData::Asks(_));
        if !is_looked_at || process.is_person(connection(cx)) {
            return Self::default();
        }
        let reason = reason_of(on_data, instructions);
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok()).unwrap_or(Value::Null);
        let store = store(process, cx);
        match (path, store) {
            (TAKING_OUT, Some(store)) => taking_out(process, cx, &store, &args).unwrap_or_default(),
            (REMOVING, Some(store)) => removing(&store, &args, reason).unwrap_or_default(),
            (KEEPING_ON_PC, Some(store)) => keeping(process, &store, &args, reason).unwrap_or_default(),
            (PUTTING | IMPORTING, Some(store)) => {
                let over = over(process, &store, command, &args);
                let asks = reason.map(|reason| says(reason, command, &args));
                Weight::of(process, cx, (path, &args)).map(|weight| weight.shown(over, asks)).unwrap_or_default()
            }
            (_, store) => Self {
                says: reason.map(|reason| result_says(store.as_deref(), (reason, command), &args)).unwrap_or_default(),
                mark: store.and_then(|store| over(process, &store, command, &args)).map(bytes_of).unwrap_or_default(),
            },
        }
    }

    /// Whether the command at `path` looks for what let it run; also where it is `bound` for another reason.
    pub fn is_bound(&self, path: &str, bound: bool) -> bool {
        bound || matches!(path, TAKING_OUT | REMOVING | KEEPING_ON_PC | CALLING) || !self.mark.is_empty()
    }
}

/// Why a call ruled as `on_data` that writes the files `instructions` asks, where it does.
fn reason_of(on_data: OnData, instructions: &[String]) -> Option<DataReason> {
    match on_data {
        OnData::Asks(reason) => Some(reason),
        _ if !instructions.is_empty() => Some(DataReason::TakesOut),
        _ => None,
    }
}

fn bytes_of(mark: Mark) -> Vec<u8> {
    mark.as_bytes().to_vec()
}

/// Whether a call of one who is no person takes the place of an entry only as it lay there when the call was let.
pub(crate) fn is_held(process: &impl DataHost) -> bool {
    locked(process.data_rules()).remove
}

/// What lies where the call `command` with `args` takes a place, where it is held to that.
fn over(process: &impl DataHost, store: &Store, command: &str, args: &Value) -> Option<Mark> {
    let paths = asks::taken(command, args).filter(|paths| !paths.is_empty() && is_held(process))?;
    let paths = asks::with_beside(store, command, paths);
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    // it takes their places one after the other
    let is_each = command == "take_from_pc";
    Some(if is_each {
        Each::at(store, &paths).mark
    } else {
        Lying::at(store, &paths).mark
    })
}

/// The store of the project of the caller of `cx`.
fn store(process: &impl DataHost, cx: &CallContext) -> Option<Arc<Store>> {
    let session = process.session_of(cx).ok()?;
    Some(Arc::clone(session.tapes().captures().store()))
}

fn removing(store: &Store, args: &Value, reason: Option<DataReason>) -> Option<Shown> {
    let paths = asks::taken("remove", args)?;
    let paths = outermost(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let there = Lying::at(store, &paths);
    let asks = reason.map_or_else(|| sw_actors::removes(&paths), |reason| sw_actors::question(reason, "remove", &paths));
    let entries = match there.entries.get() {
        1 => "1 entry".to_owned(),
        entries => format!("{entries} entries"),
    };
    Some(Shown { mark: bytes_of(there.mark), says: format!("{asks}: {entries}") })
}

#[cfg(not(target_arch = "wasm32"))]
fn taking_out(process: &impl DataHost, cx: &CallContext, store: &Arc<Store>, args: &Value) -> Option<Shown> {
    let (entries, (to, replace)) = wanted(args)?;
    // what is no file, or goes where none may, is refused as the command runs
    let places = asks::targets(process, cx, (to, &entries)).ok()?.places(&entries).ok()?;
    let there = TakingOut::of(store, &entries, &crate::goes::taking(store, (&entries, places), replace).ok()?);
    let version = match (entries.len(), there.version.get()) {
        (1, version) => format!(", version {version}"),
        _ => String::new(),
    };
    let asks = sw_actors::question(DataReason::TakesOut, "take_out", &entries);
    Some(Shown {
        mark: bytes_of(there.mark),
        says: format!("{asks}: {}{version}, {}", told(there.size), place(process, to, replace)),
    })
}

/// A call that keeps entries on this PC. What does not go there is refused as the command runs.
#[cfg(not(target_arch = "wasm32"))]
fn keeping(process: &impl DataHost, store: &Arc<Store>, args: &Value, reason: Option<DataReason>) -> Option<Shown> {
    let entries = args.get("paths")?.as_array()?.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    let replace = args.get("replace")?.as_bool()?;
    let asks = reason.map(|reason| sw_actors::question(reason, "keep_on_pc", &entries)).unwrap_or_default();
    let places = crate::kept_on_pc::needed(process).ok()?;
    let Ok(there) = sw_places::Keeping::new(&places, store, &entries, replace) else {
        return Some(Shown { mark: Vec::new(), says: asks });
    };
    let version = match entries.as_slice() {
        [one] => format!(": version {}", store.path_trail(one, ww_si::Count::new(u32::MAX)).steps.len()),
        _ => String::new(),
    };
    let over = if there.goes_over() { ", over what this PC keeps there" } else { "" };
    let says = if asks.is_empty() { asks } else { format!("{asks}{version}{over}") };
    Some(Shown { mark: bytes_of(there.mark()), says })
}

/// The browser keeps nothing on this PC.
#[cfg(target_arch = "wasm32")]
fn keeping(_process: &impl DataHost, _store: &Arc<Store>, _args: &Value, _reason: Option<DataReason>) -> Option<Shown> {
    None
}

/// The browser writes no files by path.
#[cfg(target_arch = "wasm32")]
fn taking_out(_process: &impl DataHost, _cx: &CallContext, _store: &Arc<Store>, _args: &Value) -> Option<Shown> {
    None
}

/// The paths of the entries that a call with `args` takes out, with where to and whether it replaces what lies there.
#[cfg(not(target_arch = "wasm32"))]
fn wanted(args: &Value) -> Option<(Vec<&str>, (&str, bool))> {
    let what = args.get("what")?;
    let entries = what.get("entries")?.as_array()?.iter();
    let entries = entries.map(|entry| entry.get("path")?.as_str()).collect::<Option<_>>()?;
    Some((entries, (what.get("to")?.as_str()?, what.get("replace")?.as_bool()?)))
}

/// Where a call writes, in words.
#[cfg(not(target_arch = "wasm32"))]
fn place(process: &impl DataHost, to: &str, replace: bool) -> String {
    let file = asks::whole(process, to);
    let over = if !replace || !file.exists() {
        ""
    } else if file.is_dir() {
        ", over the files of those names there"
    } else {
        ", over the file there"
    };
    format!("to {}{over}", sw_actors::quoted(&file.to_string_lossy()))
}

/// [says], which for a run of a recipe names the tables that go with the result in `store`.
fn result_says(store: Option<&Store>, (reason, command): (DataReason, &str), args: &Value) -> String {
    let replaced = asks::taken(command, args).unwrap_or_default();
    let mut all = store.map(|store| asks::with_beside(store, command, replaced)).unwrap_or_default();
    if command == "recipes.run_each" {
        // it names every place that it may take, and most are empty
        all.retain(|path| store.is_some_and(|store| store.path_value(path).is_some()));
    }
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    match all.as_slice() {
        [_, ..] if command == "recipes.run_each" => sw_actors::replaces_each(&all),
        [result, beside @ ..] if command == "recipes.run" && !beside.is_empty() => sw_actors::replaces_result(result, beside),
        _ => says(reason, command, args),
    }
}

/// What `command` with `args` asks for `reason`.
fn says(reason: DataReason, command: &str, args: &Value) -> String {
    let entries = match reason {
        DataReason::ReadsAFile => read(args),
        DataReason::RemovesAPersons | DataReason::TakesOut => asks::taken(command, args),
    };
    let entries = entries.unwrap_or_default();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    sw_actors::question(reason, command, &entries)
}

/// The file that a call with `args` reads.
fn read(args: &Value) -> Option<Vec<String>> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let from = args.get("new").unwrap_or(args).get("from");
    let of_import = from.and_then(|from| text(from.get("Disk")?).or_else(|| text(from.get("Kept")?)));
    let of_entry = || text(args.get("at")?.get("path")?);
    of_import.or_else(of_entry).or_else(|| text(args.get("under")?)).map(|path| vec![path])
}

/// How much a call takes into the project, against the settings data.ask_above and data.keep_free.
#[derive(Debug)]
pub struct Weight {
    /// The path in the project.
    path: String,
    /// The part that comes, all of a file for an import.
    part: PartSize,
    /// Whether it is one of [PUTTING], not a file at once.
    is_part: bool,
    /// What it comes to.
    weighed: Weighed,
    ask_above: Bytes<u64>,
    keep_free: Bytes<u64>,
}

impl Weight {
    /// Of the call at `path`, [PUTTING] or [IMPORTING], of the caller of `cx` with `args`; `None` where they do not say.
    fn of(process: &impl DataHost, cx: &CallContext, (path, args): (&str, &Value)) -> Option<Self> {
        let session = process.session_of(cx).ok()?;
        let data = locked(process.settings()).settings_of(session.id()).data;
        let room = Room { free: session.free(), keep: data.keep_free };
        let is_import = path == IMPORTING;
        let of = args.get(if is_import { "new" } else { "part" })?;
        let to = of.get("path")?.as_str()?;
        let (part, weighed) = if is_import {
            let size = Bytes::new(crate::import::size(process, cx, Some(of)).ok()?.unwrap_or(0));
            let part = PartSize { at: Bytes::new(0), adds: size, whole: None };
            (part, Weighed::alone(size, room, data.ask_above))
        } else {
            weigh(process, cx, &*session, (to, of), (room, data.ask_above))?
        };
        Some(Self {
            path: to.to_owned(),
            part,
            is_part: !is_import,
            weighed,
            ask_above: data.ask_above,
            keep_free: data.keep_free,
        })
    }

    /// Whether the call at `path` of the caller of `cx` with `args` asks the person for how much it takes; one that does not say
    /// does.
    pub fn asks(process: &impl DataHost, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> bool {
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
        let weight = args.and_then(|args| Self::of(process, cx, (path, &args)));
        weight.is_none_or(|weight| weight.weighed.is_large || weight.weighed.fills)
    }

    /// What it shows, with what the call takes the place of and what it `asks` besides.
    fn shown(&self, over: Option<Mark>, asks: Option<String>) -> Shown {
        let Weighed { is_large, fills, .. } = self.weighed;
        let says: Vec<String> = (is_large || fills).then(|| self.says()).into_iter().chain(asks).collect();
        let coming = Coming {
            path: &self.path,
            at: self.part.at,
            end: self.part.end(),
            whole: self.part.whole,
            over,
        };
        // a part that asks nothing and takes no place needs no leave: there are many of them
        let is_free = self.is_part && !is_large && !fills && over.is_none();
        Shown {
            mark: if is_free {
                Vec::new()
            } else {
                bytes_of(coming.mark(Let { is_large, fills }))
            },
            says: says.join("; it "),
        }
    }

    fn says(&self) -> String {
        let Weighed { size, is_whole, others, is_large, fills } = self.weighed;
        let mut says = format!("{}: {}", sw_actors::takes_in(&self.path), told(size));
        if !is_whole {
            says.push_str(" so far, its whole size not said");
        }
        if is_large && others > Bytes::new(0) {
            says.push_str(&format!(", after {} it began and did not finish", told(others)));
        }
        if is_large {
            says.push_str(&format!(", more than {}", told(self.ask_above)));
        }
        if fills {
            says.push_str(&format!(", which leaves less than {} free on the drive", told(self.keep_free)));
        }
        if fills && !is_whole {
            says.push_str("; a yes lets it take half of what is left");
        }
        says
    }
}

/// The part `of` a file at `to`, and what it comes to in `room` and against `limit`; `None` where it does not say.
fn weigh(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (to, of): (&str, &Value),
    (room, limit): (Room, Bytes<u64>),
) -> Option<(PartSize, Weighed)> {
    let (part, is_last) = part(of)?;
    let me = process.actors().me(connection(cx)).ok()?;
    let puts = session.moving().puts(session.tapes().captures().store());
    let weighed = puts.weigh(giver(cx, &me), (to, part), room, limit);
    Some((part, Weighed { is_whole: weighed.is_whole || is_last, ..weighed }))
}

/// How much the `part` of a file gives, and whether it is the last; `None` where it does not say.
fn part(part: &Value) -> Option<(PartSize, bool)> {
    let size = |name: &str| -> Option<Bytes<u64>> { ww_si::exact_units::serde::with_unit::deserialize(part.get(name)?).ok() };
    let content = part.get("content")?;
    let text = || content.get("Text")?.as_str().map(str::len);
    let whole = match part.get("whole") {
        None | Some(Value::Null) => None,
        Some(_) => Some(size("whole")?),
    };
    let adds = Bytes::new(content.get("Bytes").map_or_else(text, bytes)? as u64);
    Some((PartSize { at: size("at")?, adds, whole }, part.get("is_last")?.as_bool()?))
}

/// How many bytes `value` is, two digits each or a list of numbers.
fn bytes(value: &Value) -> Option<usize> {
    value.as_str().map(|digits| digits.len().div_ceil(2)).or_else(|| value.as_array().map(Vec::len))
}

/// Who gives a part of a file: the caller of `cx`, who is `me`.
pub(crate) fn giver(cx: &CallContext, me: &ActorInfoOwned) -> Giver {
    Giver {
        connection: u64::from(connection(cx).0),
        actor: me.id,
        is_person: me.kind == ActorKind::Person,
    }
}

/// What let the caller of `cx` give `part`.
pub(crate) async fn put_leave(process: &impl DataHost, cx: &CallContext, session: &impl DataSession, part: &NewPartOwned) -> Reply<Leave> {
    let path = part.path.0.as_str();
    let over = if part.replace && part.is_last {
        seen(process, cx, session, path).await?
    } else {
        None
    };
    let end = part.at.saturating_add(sw_data::files::adds(part));
    let coming = Coming { path, at: part.at, end, whole: part.whole, over };
    came(process, cx, PUTTING, coming)
}

/// What let the caller of `cx` import a file of `size` to `path`.
pub(crate) async fn import_leave(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (path, replace, size): (&str, bool, Bytes<u64>),
) -> Reply<Leave> {
    let over = if replace { seen(process, cx, session, path).await? } else { None };
    came(process, cx, IMPORTING, Coming { path, at: Bytes::new(0), end: size, whole: None, over })
}

/// What let the caller of `cx` have `coming` in by the call at `command`. A person needs no leave.
fn came(process: &impl DataHost, cx: &CallContext, command: &str, coming: Coming<'_>) -> Reply<Leave> {
    if process.is_person(connection(cx)) {
        return Ok(Leave::default());
    }
    for (is_large, fills) in [(true, true), (true, false), (false, true), (false, false)] {
        let lets = Let { is_large, fills };
        if let Some(left) = leave(process, cx, command, (coming.mark(lets).as_bytes(), &[])) {
            let is_a_persons = left.is_a_persons();
            // the room to keep is the person's alone to give
            return Ok(Leave {
                lets: Let { is_large, fills: fills && is_a_persons },
                over: coming.over,
            });
        }
    }
    if command == PUTTING && coming.over.is_none() {
        // the gate asked nothing about it
        return Ok(Leave::default());
    }
    Err(changed())
}

pub(crate) fn changed() -> CallError<DataError> {
    CallError::Api(DataError::Path { why: PathError::Changed })
}

/// What lies at `path` now, for a caller of `cx` who takes its place only as it lay there when the call was let.
async fn seen(process: &impl DataHost, cx: &CallContext, session: &impl DataSession, path: &str) -> Reply<Option<Mark>> {
    let path = path.to_owned();
    looked_at(process, cx, session, move |store| Lying::at(store, &[&path]).mark).await
}

/// What `look` finds now in the project of `session`, for a caller of `cx` who takes a place only as it was when the call was
/// let; `None` for any other.
pub(crate) async fn looked_at<T: Send + 'static>(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    look: impl FnOnce(&Store) -> T + Send + 'static,
) -> Reply<Option<T>> {
    if process.is_person(connection(cx)) || !is_held(process) {
        return Ok(None);
    }
    let store = Arc::clone(session.tapes().captures().store());
    Ok(Some(blocking(&**session.tasks(), TABLE_TASK, move || look(&store)).await?))
}

/// What lies at `path`, whose place the call at `command` of the caller of `cx` takes, where the call was let run on that.
///
/// # Errors
///
/// [PathError::Changed].
pub(crate) async fn held(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    (command, path): (&str, &str),
) -> Reply<Option<Mark>> {
    let seen = seen(process, cx, session, path).await?;
    if seen.is_some() && leave_of(process, cx, command, (seen.as_ref(), &[])).is_none() {
        return Err(changed());
    }
    Ok(seen)
}

/// What let the call at `path` of the caller of `cx` run, on the state of this mark and with these files of instructions; taken
/// out. `None` where the gate let it run on another state, or not at all.
pub(crate) fn leave(process: &impl DataHost, cx: &CallContext, path: &str, (mark, files): (&[u8], &[String])) -> Option<Binding> {
    process.leaves().take_exact(&BindingKey::of(cx, Access::Call, path), mark, files)
}

/// [leave] for a mark that may be none, a person's.
pub(crate) fn leave_of(
    process: &impl DataHost,
    cx: &CallContext,
    path: &str,
    (mark, files): (Option<&Mark>, &[String]),
) -> Option<Binding> {
    leave(process, cx, path, (mark.map_or(&[], |mark| mark.as_bytes()), files))
}

//! What a question about data shows the person (DATA-9), and that their yes counts for that alone.
//!
//! The gate leaves the mark of what lay there as it asked. The command looks for a leave with the mark of what lies there now:
//! what changed in between runs on no yes.

use crate::data_asks::{self, OnData, REMOVING, TAKING_OUT};
use crate::gate::{Args, Binding, BindingKey};
use crate::process::Process;
use serde_json::Value;
use std::sync::Arc;
use sw_actors::DataReason;
use sw_capture::eventfull_store::Store;
use sw_data::seen::{Mark, Removing, TakingOut, told};
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use ww_si::Bytes;

/// The command that puts a file into the project, part by part.
pub(crate) const PUTTING: &str = "data.put_file";
/// Takes a file on disk in, which may be as large.
pub(crate) const IMPORTING: &str = "data.import";

/// What the gate shows of a call on data, and what it leaves for its command.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    /// The state the call was let run on; empty for a person's, and for one that looks at none.
    pub(crate) mark: Vec<u8>,
    /// What the call asks in words, where it asks.
    pub(crate) says: String,
}

impl Shown {
    /// Of the call at `path` of the caller of `cx` with `args`, ruled as `on_data` and writing the files `instructions`.
    pub(crate) fn of(
        process: &Process,
        cx: &CallContext,
        (path, args): (&str, &Args<'_>),
        (on_data, instructions): (OnData, &[String]),
    ) -> Self {
        let Some(command) = path.strip_prefix("data.") else {
            return Self::default();
        };
        let is_looked_at = matches!(path, TAKING_OUT | REMOVING | PUTTING | IMPORTING) || matches!(on_data, OnData::Asks(_));
        if !is_looked_at || process.is_person(connection(cx)) {
            return Self::default();
        }
        if matches!(path, PUTTING | IMPORTING) {
            let weight = Weight::of(process, cx, (path, args));
            if weight.asks() {
                return weight.shown();
            }
        }
        let reason = match on_data {
            OnData::Asks(reason) => Some(reason),
            _ if !instructions.is_empty() => Some(DataReason::TakesOut),
            _ => None,
        };
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok()).unwrap_or(Value::Null);
        let store = store(process, cx);
        match (path, store) {
            (TAKING_OUT, Some(store)) => taking_out(process, &store, &args).unwrap_or_default(),
            (REMOVING, Some(store)) => removing(&store, &args, reason).unwrap_or_default(),
            _ => Self {
                mark: Vec::new(),
                says: reason.map(|reason| says(reason, command, &args)).unwrap_or_default(),
            },
        }
    }

    /// Whether the command at `path` looks for what let it run; also where it is `bound` for another reason.
    pub(crate) fn is_bound(&self, path: &str, bound: bool) -> bool {
        bound || matches!(path, TAKING_OUT | REMOVING) || !self.mark.is_empty()
    }
}

/// The store of the project of the caller of `cx`.
fn store(process: &Process, cx: &CallContext) -> Option<Arc<Store>> {
    let session = process.session(cx).ok()?;
    Some(Arc::clone(session.tapes().captures().store()))
}

fn removing(store: &Store, args: &Value, reason: Option<DataReason>) -> Option<Shown> {
    let paths = data_asks::taken("remove", args)?;
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let there = Removing::of(store, &paths);
    let asks = reason.map_or_else(|| sw_actors::removes(&paths), |reason| sw_actors::question(reason, "remove", &paths));
    let entries = match there.entries.get() {
        1 => "1 entry".to_owned(),
        entries => format!("{entries} entries"),
    };
    Some(Shown {
        mark: there.mark.as_bytes().to_vec(),
        says: format!("{asks}: {entries}"),
    })
}

fn taking_out(process: &Process, store: &Store, args: &Value) -> Option<Shown> {
    let what = args.get("what")?;
    let (to, replace) = (what.get("to")?.as_str()?, what.get("replace")?.as_bool()?);
    let entries = paths(what)?;
    // what is no file is refused as the command runs
    let there = TakingOut::of(store, &entries, (to, replace)).ok()?;
    let version = match (entries.len(), there.version.get()) {
        (1, version) => format!(", version {version}"),
        _ => String::new(),
    };
    let asks = sw_actors::question(DataReason::TakesOut, "take_out", &entries);
    Some(Shown {
        mark: there.mark.as_bytes().to_vec(),
        says: format!("{asks}: {}{version}, {}", told(there.size), place(process, to, replace)),
    })
}

/// The paths of the entries that `what` takes out.
fn paths(what: &Value) -> Option<Vec<&str>> {
    let entries = what.get("entries")?.as_array()?.iter();
    entries.map(|entry| entry.get("path")?.as_str()).collect()
}

/// Where a call writes, in words.
#[cfg(not(target_arch = "wasm32"))]
fn place(process: &Process, to: &str, replace: bool) -> String {
    let file = data_asks::whole(process, to);
    let over = if !replace || !file.exists() {
        ""
    } else if file.is_dir() {
        ", over the files of those names there"
    } else {
        ", over the file there"
    };
    format!("to {}{over}", file.display())
}

#[cfg(target_arch = "wasm32")]
fn place(_process: &Process, to: &str, _replace: bool) -> String {
    format!("to {to}")
}

/// What `command` with `args` asks for `reason`.
fn says(reason: DataReason, command: &str, args: &Value) -> String {
    let entries = match reason {
        DataReason::ReadsAFile => read(args),
        DataReason::RemovesAPersons | DataReason::TakesOut => data_asks::taken(command, args),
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
#[derive(Debug, Default)]
pub(crate) struct Weight {
    /// Its arguments do not say.
    is_unknown: bool,
    /// The path in the project.
    path: String,
    /// The file with this call.
    size: Bytes<u64>,
    /// What was begun and not finished before it, where it counts.
    given_up: Bytes<u64>,
    /// What data.ask_above says, where the call passes it: a file is asked for once.
    passes: Option<Bytes<u64>>,
    /// What data.keep_free says, where the call leaves less.
    leaves_less: Option<Bytes<u64>>,
}

impl Weight {
    /// Of the call at `path`, [PUTTING] or [IMPORTING], of the caller of `cx` with `args`.
    pub(crate) fn of(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Self {
        let Ok(session) = process.session(cx) else {
            return Self::default();
        };
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
        let unknown = Self { is_unknown: true, ..Self::default() };
        let data = locked(&process.settings).settings_of(session.id).data;
        let is_import = path == IMPORTING;
        let of = args.as_ref().and_then(|args| args.get(if is_import { "new" } else { "part" }));
        let Some(to) = of.and_then(|of| of.get("path")?.as_str()) else {
            return unknown;
        };
        let puts = session.moving.puts(session.tapes().captures().store());
        let coming = if is_import {
            crate::data_import::size(process, cx, of).ok().map(|size| (0, size.unwrap_or(0)))
        } else {
            of.and_then(part)
        };
        let Some((at, adds)) = coming else {
            return unknown;
        };
        let may_fill = !is_import && puts.may_fill(u64::from(connection(cx).0), to);
        let given_up = if is_import { Bytes::new(0) } else { puts.given_up() };
        let free = crate::data_tables::free(&session);
        let is_short = !may_fill && sw_data::disk::room(free, data.keep_free, Bytes::new(adds)).is_err();
        Self {
            is_unknown: false,
            path: to.to_owned(),
            size: Bytes::new(at.saturating_add(adds)),
            given_up,
            passes: passes((at, adds), given_up.get(), data.ask_above.get()).then_some(data.ask_above),
            leaves_less: is_short.then_some(data.keep_free),
        }
    }

    /// Whether it asks the person.
    pub(crate) const fn asks(&self) -> bool {
        self.is_unknown || self.passes.is_some() || self.leaves_less.is_some()
    }

    fn shown(&self) -> Shown {
        if self.is_unknown {
            return Shown::default();
        }
        let mut says = format!("{}: {}", sw_actors::takes_in(&self.path), told(self.size));
        if let Some(limit) = self.passes {
            if self.given_up.get() > 0 {
                says.push_str(&format!(", after {} it began and did not finish", told(self.given_up)));
            }
            says.push_str(&format!(", more than {}", told(limit)));
        }
        if let Some(keep) = self.leaves_less {
            says.push_str(&format!(", which leaves less than {} free on the drive", told(keep)));
        }
        let mark = if self.leaves_less.is_some() {
            filling(&self.path)
        } else {
            Vec::new()
        };
        Shown { mark, says }
    }
}

/// Whether the bytes `adds` of a file at `at` take it past `limit`: alone, or with the bytes `given_up` before.
const fn passes((at, adds): (u64, u64), given_up: u64, limit: u64) -> bool {
    let before = at.saturating_add(given_up);
    let alone = at <= limit && limit < at.saturating_add(adds);
    let with_them = before <= limit && limit < before.saturating_add(adds);
    // nothing of it was asked for yet
    let from_the_start = at == 0 && given_up > limit;
    alone || with_them || from_the_start
}

/// Where the `part` of a file begins and how many bytes it adds; `None` where it does not say.
fn part(part: &Value) -> Option<(u64, u64)> {
    let at: Bytes<u64> = ww_si::exact_units::serde::with_unit::deserialize(part.get("at")?).ok()?;
    let content = part.get("content")?;
    let text = || content.get("Text")?.as_str().map(str::len);
    Some((at.get(), content.get("Bytes").map_or_else(text, bytes)? as u64))
}

/// How many bytes `value` is, two digits each or a list of numbers.
fn bytes(value: &Value) -> Option<usize> {
    value.as_str().map(|digits| digits.len().div_ceil(2)).or_else(|| value.as_array().map(Vec::len))
}

/// The mark of a call that puts a file at `path` into the room to keep.
fn filling(path: &str) -> Vec<u8> {
    format!("fills {path}").into_bytes()
}

/// Whether the person let the call at `command` of the caller of `cx`, which puts a file at `path`, have the room to keep.
pub(crate) fn may_fill(process: &Process, cx: &CallContext, command: &str, path: &str) -> bool {
    leave(process, cx, command, (&filling(path), &[])).is_some_and(|left| left.is_a_persons())
}

/// What let the call at `path` of the caller of `cx` run, on the state of this mark and with these files of instructions; taken
/// out. `None` where the gate let it run on another state, or not at all.
pub(crate) fn leave(process: &Process, cx: &CallContext, path: &str, (mark, files): (&[u8], &[String])) -> Option<Binding> {
    locked(&process.bindings).take_exact(&BindingKey::of(cx, Access::Call, path), mark, files)
}

/// [leave] for a mark that may be none, a person's.
pub(crate) fn leave_of(process: &Process, cx: &CallContext, path: &str, (mark, files): (Option<&Mark>, &[String])) -> Option<Binding> {
    leave(process, cx, path, (mark.map_or(&[], |mark| mark.as_bytes()), files))
}

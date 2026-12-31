//! The calls of `data` that ask the person first, as their setting says, and those the gate refuses (DATA-9).
//!
//! What each command counts as is [sw_actors::asks]'s to say. Here are the arguments it needs, read from the call.

use crate::calls;
#[cfg(not(target_arch = "wasm32"))]
use crate::goes::Goes;
use crate::host::DataHost;
use serde_json::Value;
use std::path::{Path, PathBuf};
use sw_actors::{DataCall, DataFrom, DataReason, DataRules, Rights};
use sw_api_types::{ActorId, ActorKind, DataRoot, Effects};
use sw_calls::Args;
use sw_capture::eventfull_store::Store;
use sw_data_api::RECIPE_SERIES_MAX;
#[cfg(not(target_arch = "wasm32"))]
use sw_data_api::{DataError, DiskError};
use sw_scripts::ScriptedSession;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;

/// The command that writes entries to disk.
pub const TAKING_OUT: &str = "data.take_out";

/// The command that keeps export settings as the project's own: they lie at the path of one setting.
pub(crate) const KEEPING_EXPORTS: &str = "session.exports.set_project_settings";

/// How a call is ruled as one on data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnData {
    /// As any other: it is none on data, a person's, or one the setting says nothing of.
    AsAny,
    /// It asks the person first.
    Asks(DataReason),
    /// It asks the person each time, whoever calls, a person too.
    AsksAnyone,
    /// The setting asks nothing, and stands in for the built-in policy.
    Settled,
}

impl OnData {
    /// What decides the call, where `by_itself` would.
    pub fn rights(self, by_itself: Rights) -> Rights {
        match (self, by_itself) {
            (Self::Asks(_), Rights::Policy) => Rights::Asks,
            (Self::AsksAnyone, _) => Rights::AsksAnyone,
            (Self::Settled, Rights::Policy) => Rights::Settled(Effects::PERSIST),
            _ => by_itself,
        }
    }
}

/// The command of `data` that the call at `path` is ruled as; `None` for one that touches no data.
///
/// Three commands of other areas do what one of `data` does: `layouts.open_widget` shows an entry too, [KEEPING_EXPORTS] sets a
/// setting of the project, and `session.history.revert` takes back an entry of any actor. That one names no path, so under the rule it always asks: it
/// may take back what the person put in.
fn command_of(path: &str) -> Option<&str> {
    match path {
        "layouts.open_widget" => Some("open"),
        "session.history.revert" => Some("go_back"),
        KEEPING_EXPORTS => Some("set_setting"),
        _ => path.strip_prefix("data."),
    }
}

/// How the call at `path` of the caller of `cx`, with the arguments `args`, is ruled as one on data.
///
/// # Errors
///
/// Why it is refused, whatever the policy says: it takes data out to a file the caller may not write.
pub fn ruled(process: &impl DataHost, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Result<OnData, String> {
    let Some(command) = command_of(path) else {
        return Ok(OnData::AsAny);
    };
    // An unknown caller is refused by the actors.
    let kind = process.actors().me(connection(cx)).map_or(ActorKind::Person, |me| me.kind);
    if path == calls::CALLING {
        return Ok(calls::ruled(process, args, kind == ActorKind::Person));
    }
    if kind == ActorKind::Person {
        return Ok(OnData::AsAny);
    }
    let rules = *locked(process.data_rules());
    let is_out = path == TAKING_OUT;
    let read = if is_out || rules != DataRules::default() {
        Read::of(process, cx, (command, args))
    } else {
        Read::default()
    };
    let call = DataCall { command, made_by: &read.made_by, from: read.from };
    if is_out {
        let Some(out) = &read.out else {
            // What it writes cannot be told: a person sees that and can only refuse.
            return Ok(OnData::Asks(DataReason::TakesOut));
        };
        may_write(process, out)?;
    }
    Ok(match sw_actors::asks(call, rules, kind) {
        Some(reason) => OnData::Asks(reason),
        None if sw_actors::is_settled(command) => OnData::Settled,
        None => OnData::AsAny,
    })
}

/// The command that removes entries.
pub(crate) const REMOVING: &str = "data.remove";

/// What a call says of itself.
#[derive(Debug, Default)]
struct Read {
    made_by: Vec<ActorKind>,
    from: DataFrom,
    /// Where data is taken out to.
    out: Option<Out>,
}

impl Read {
    /// What `args` of the call `command` of the caller of `cx` say; what cannot be read counts as a person's entry and a file
    /// on disk.
    fn of(process: &impl DataHost, cx: &CallContext, (command, args): (&str, &Args<'_>)) -> Self {
        if !NAMING.contains(&command) {
            return Self::default();
        }
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
        let args = args.as_ref();
        let taken = args.and_then(|args| taken(command, args));
        let makers = taken.map_or_else(|| vec![None], |paths| makers(process, cx, (command, &paths)));
        Self {
            made_by: sw_actors::makers(makers),
            from: args.map_or(DataFrom::Unknown, |args| if command == "open" { opened(args) } else { imported(args) }),
            out: args.and_then(Out::of),
        }
    }
}

/// The kinds of those who put or changed what lies at `paths` in the project of the caller of `cx`, a folder as all it holds;
/// none for a path where nothing lies.
fn makers(process: &impl DataHost, cx: &CallContext, (command, paths): (&str, &[String])) -> Vec<Option<ActorKind>> {
    // a folder of this PC does not say who put a file in: each counts as a person's
    let Some(session) = process.session_of(cx).ok().filter(|_| command != "keep_on_pc") else {
        return paths.iter().map(|_path| None).collect();
    };
    let store = std::sync::Arc::clone(session.tapes().captures().store());
    let paths = with_beside(&store, command, paths.to_vec());
    let paths = sw_data::seen::outermost(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let makers: std::collections::BTreeSet<_> = paths.iter().flat_map(|path| sw_data::edit::makers(&store, path)).collect();
    // an actor of another day may be anyone
    makers
        .into_iter()
        .map(|by| (!sw_calls::is_a_person(process.actors(), ActorId(by.0))).then_some(ActorKind::Agent))
        .collect()
}

/// The commands whose arguments decide how they are ruled.
const NAMING: [&str; 18] = [
    "create",
    "create_whole",
    "put_file",
    "set",
    "remove",
    "derive",
    "preview_import",
    "import",
    "open",
    "go_back",
    "take_out",
    "keep_on_pc",
    "take_from_pc",
    "bring_in_old",
    "set_setting",
    "recipes.put",
    "recipes.run",
    "recipes.run_each",
];

/// Where an import with `args` reads. `data.import` holds that in `new`, `data.preview_import` beside its choices.
fn imported(args: &Value) -> DataFrom {
    args.get("new").unwrap_or(args).get("from").map_or(DataFrom::Unknown, from)
}

/// Where an import reads: the variant of `ImportFrom`.
fn from(source: &Value) -> DataFrom {
    let variants = [("Disk", DataFrom::Disk), ("Kept", DataFrom::Kept), ("Text", DataFrom::Text)];
    let found = variants.into_iter().find(|(name, _)| source.get(name).is_some());
    found.map_or(DataFrom::Unknown, |(_, from)| from)
}

/// Whether what `data.open` or `layouts.open_widget` with `args` opens is a file. The first names it as `at`, the second as
/// its `source`, which may be none, or no data.
fn opened(args: &Value) -> DataFrom {
    let entry = match args.get("source").map(|source| source.get("Data")) {
        Some(None) => return DataFrom::NoFile,
        Some(entry) => entry,
        None => args.get("at"),
    };
    let path = entry.and_then(|entry| entry.get("path")?.as_str());
    match path.and_then(DataRoot::split) {
        Some((DataRoot::Files, _)) => DataFrom::Kept,
        Some(_) => DataFrom::NoFile,
        None => DataFrom::Unknown,
    }
}

/// The paths of the entries whose place the call `command` with `args` takes, or that it removes; `None` when they do not
/// say.
pub(crate) fn taken(command: &str, args: &Value) -> Option<Vec<String>> {
    match command {
        "set" | "go_back" => one(args),
        "remove" => paths(args),
        "set_setting" => setting(args).map(|key| vec![sw_data::settings::path_of(&key)]),
        _ => replaced(command, args),
    }
}

/// `paths` that `command` takes the place of, as [taken] tells them, and for a run of a recipe those of the tables that go with
/// each result there: the call does not name them.
pub(crate) fn with_beside(store: &Store, command: &str, mut paths: Vec<String>) -> Vec<String> {
    if matches!(command, "recipes.run" | "recipes.run_each") {
        let beside: Vec<String> = paths.iter().flat_map(|path| sw_recipes::beside(store, path)).collect();
        paths.extend(beside);
    }
    paths
}

/// The paths of the summary and of the results that a run of a recipe on many tables, `new`, makes; `None` where it does not
/// say them, or names more tables than it may.
fn of_series(new: &Value) -> Option<Vec<String>> {
    let tables = new.get("tables")?.as_array().filter(|tables| tables.len() <= RECIPE_SERIES_MAX)?.iter();
    let tables = tables.map(|table| table.get("path")?.as_str()).collect::<Option<Vec<_>>>()?;
    let results = match new.get("results") {
        None | Some(Value::Null) => None,
        Some(folder) => Some(folder.as_str()?),
    };
    Some(sw_recipes::series_paths(new.get("path")?.as_str()?, results, tables))
}

/// The key of the setting that a call with `args` sets: [KEEPING_EXPORTS] gives settings and names no key.
fn setting(args: &Value) -> Option<String> {
    let exports = || args.get("settings").map(|_settings| sw_settings::project_keys::EXPORT_GROUPS.to_owned());
    text(args, "key").or_else(exports)
}

/// [taken] of a command that takes a place only when it is told to `replace` what lies there.
fn replaced(command: &str, args: &Value) -> Option<Vec<String>> {
    match command {
        "create" | "create_whole" | "derive" | "import" | "recipes.run" => {
            args.get("new").and_then(|new| where_told(new, "replace", || one(new)))
        }
        "recipes.run_each" => args.get("new").and_then(|new| where_told(new, "replace", || of_series(new))),
        // The last part puts the file in its place.
        "put_file" => {
            let part = args.get("part")?;
            where_told(part, "replace", || where_told(part, "is_last", || one(part)))
        }
        "recipes.put" => where_told(args, "replace", || one(args)),
        "keep_on_pc" => where_told(args, "replace", || paths(args)),
        "take_from_pc" => where_told(args, "replace", || {
            let entries = args.get("entries")?.as_array()?.iter();
            entries.map(|entry| text(entry, "path")).collect()
        }),
        // An import that only shows, a file on disk, and old items, which go to free places.
        _ => Some(Vec::new()),
    }
}

/// The `paths` where `of` says yes to `name`, none where it says no.
fn where_told(of: &Value, name: &str, paths: impl FnOnce() -> Option<Vec<String>>) -> Option<Vec<String>> {
    if of.get(name)?.as_bool()? { paths() } else { Some(Vec::new()) }
}

fn text(of: &Value, name: &str) -> Option<String> {
    of.get(name)?.as_str().map(str::to_owned)
}

/// The one path of `of`.
fn one(of: &Value) -> Option<Vec<String>> {
    text(of, "path").map(|path| vec![path])
}

/// The list of paths of `args`.
fn paths(args: &Value) -> Option<Vec<String>> {
    let paths = args.get("paths")?.as_array()?.iter();
    paths.map(|path| path.as_str().map(str::to_owned)).collect()
}

/// Where a call takes data out to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Out {
    /// The file, or the folder the entries go into, each under its own name.
    to: String,
    /// The paths of those files in it.
    within: Vec<String>,
}

/// The file at `path` for a caller of `cx` who is no person, as a question names it: whole where it may be written.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn whole(process: &impl DataHost, path: &str) -> PathBuf {
    let folders = process.folders();
    let file = folders.and_then(|folders| writable(&folders, process.actors().reach(), path).ok());
    file.unwrap_or_else(|| PathBuf::from(path))
}

impl Out {
    /// What `args` of a call of [TAKING_OUT] say; `None` where they do not say it all.
    fn of(args: &Value) -> Option<Self> {
        let what = args.get("what")?;
        let to = text(what, "to")?;
        let entries = what.get("entries")?.as_array()?.iter();
        let paths = entries.map(|entry| entry.get("path")?.as_str()).collect::<Option<Vec<_>>>()?;
        Self::new(to, paths)
    }

    /// The entries at `paths` taken out to `to`.
    fn new<'a>(to: String, paths: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let within = |path: &str| Path::new(&to).join(path.rsplit('/').next()?).to_str().map(str::to_owned);
        let within = paths.into_iter().map(within).collect::<Option<_>>()?;
        Some(Self { to, within })
    }

    /// Those of its files that agents follow as instructions.
    fn followed(self, process: &impl DataHost) -> Vec<String> {
        let files = core::iter::once(self.to).chain(self.within);
        files.filter(|file| follows(process, Path::new(file))).collect()
    }
}

/// Refuses `out` of a caller who is no person where it may not write one of its files.
#[cfg(not(target_arch = "wasm32"))]
fn may_write(process: &impl DataHost, out: &Out) -> Result<(), String> {
    let folders = process.folders().ok_or_else(|| sw_session_host::calls::NO_FILES.to_owned())?;
    std::fs::create_dir_all(folders.projects()).map_err(|why| told(&sw_actors::PathRefused::Folder(why)))?;
    let reach = process.actors().reach();
    // Into a file nothing else goes, and what is no folder has no path below it.
    if writable(&folders, reach, &out.to)?.is_file() {
        return Ok(());
    }
    out.within.iter().try_for_each(|file| writable(&folders, reach, file).map(|_file| ()))
}

/// What an agent is told of a path refused for `why`. Of one the system does not resolve no more, as it may be anywhere.
#[cfg(not(target_arch = "wasm32"))]
fn told(why: &sw_actors::PathRefused) -> String {
    use sw_actors::PathRefused::{Absolute, Escapes, ParentDir};
    if why.is_name() || matches!(why, Absolute | ParentDir | Escapes) {
        why.to_string()
    } else {
        "the path cannot be resolved".to_owned()
    }
}

/// The file `path` names for a caller of this `reach` who is no person, once they may write it: not outside their folder, not
/// hidden, not among what is only the person's or the app's, no project that is there, and every part of it that is new by a name
/// that reads as it is. No link is on the way to it.
#[cfg(not(target_arch = "wasm32"))]
fn writable(folders: &sw_paths::Folders, reach: sw_actors::Reach, path: &str) -> Result<PathBuf, String> {
    let (by, folder) = ((reach, sw_actors::Access::Write), folders.projects());
    let file = sw_actors::confine(ActorKind::Agent, by, &folder, path).map_err(|why| told(&why))?;
    let is_theirs = sw_export_programs::is_the_persons(folders, &file).and_then(|is_theirs| Ok(is_theirs || is_the_apps(folders, &file)?));
    if is_theirs.map_err(|why| told(&why))? {
        return Err("only a person writes there".to_owned());
    }
    sw_actors::confine_unhidden(ActorKind::Agent, by, &folder, path).map_err(|why| told(&why))?;
    let is_project = file
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(sw_session_host::calls::PROJECT_EXTENSION));
    if is_project && file.exists() {
        return Err("a project's file is not written over".to_owned());
    }
    in_place(&file)
}

/// `file` with its folder as it lies on the drive, once every part of it that is new has a name that reads as it is.
#[cfg(not(target_arch = "wasm32"))]
fn in_place(file: &Path) -> Result<PathBuf, String> {
    for part in file.ancestors().take_while(|part| part.symlink_metadata().is_err()) {
        let name = part.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
        sw_data::names::check(&name).map_err(|why| why.to_string())?;
    }
    // its folder alone: a link at the place of the file is itself written over
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err("a folder is no file".to_owned());
    };
    Ok(sw_actors::resolved(folder).map_err(|why| told(&why))?.join(name))
}

/// Whether `file` is one of the app's own, outside the projects: its folders with what it keeps there, and a file of its
/// settings, which it reads wherever that lies.
#[cfg(not(target_arch = "wasm32"))]
fn is_the_apps(folders: &sw_paths::Folders, file: &Path) -> Result<bool, sw_actors::PathRefused> {
    let is_settings = file.extension().is_some_and(|found| found.eq_ignore_ascii_case("toml"))
        && file.file_stem().is_some_and(|found| found.eq_ignore_ascii_case(sw_settings::TOOL));
    let is_in = |folder: &Path| sw_actors::lies_in(folder, file);
    Ok(is_settings || (is_in(folders.root())? || is_in(folders.home())?) && !is_in(&folders.projects())?)
}

/// The browser writes no files by path.
#[cfg(target_arch = "wasm32")]
fn may_write(_process: &impl DataHost, _out: &Out) -> Result<(), String> {
    Ok(())
}

/// The files that agents follow as instructions among those the call of [TAKING_OUT] with `args` writes.
///
/// They are for a caller who is no person: the file it names, or in the folder it names each entry under its own name.
pub fn instructions(process: &impl DataHost, cx: &CallContext, args: &Args<'_>) -> Vec<String> {
    if process.is_person(connection(cx)) {
        return Vec::new();
    }
    let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
    // Arguments that cannot be read ask by themselves, in [ruled].
    args.as_ref().and_then(Out::of).map(|out| out.followed(process)).unwrap_or_default()
}

/// Where a call of [TAKING_OUT] writes `entries` for the caller of `cx` who names `to`: as [ruled] and [instructions] judged it, looked
/// at again as it runs.
///
/// # Errors
///
/// The caller may not write one of the files.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn targets(process: &impl DataHost, cx: &CallContext, (to, entries): (&str, &[&str])) -> Result<Goes, DataError> {
    let refused = || DataError::Disk { why: DiskError::Refused };
    let out = Out::new(to.to_owned(), entries.iter().copied()).ok_or_else(refused)?;
    let folders = process.folders().ok_or_else(refused)?;
    if process.is_person(connection(cx)) {
        // a relative path never means the folder the app was started in
        let to = folders.projects().join(&out.to);
        let within = out.within.iter().map(|file| folders.projects().join(file)).collect();
        return Ok(Goes { to, within, instructions: Vec::new() });
    }
    may_write(process, &out).map_err(|_why| refused())?;
    let reach = process.actors().reach();
    let named = |file: &String| writable(&folders, reach, file).map_err(|_why| refused());
    let to = named(&out.to)?;
    // into a file nothing else goes
    let within = if to.is_file() {
        Vec::new()
    } else {
        out.within.iter().map(named).collect::<Result<_, _>>()?
    };
    Ok(Goes { to, within, instructions: out.followed(process) })
}

/// Whether agents follow `file` as instructions by its name, or by that of what a link there leads to.
fn follows(process: &impl DataHost, file: &Path) -> bool {
    sw_agent::is_instructions(file) || leads_to(process, file).is_some_and(|real| sw_agent::is_instructions(&real))
}

/// The file that `file`, a relative one in the projects folder, leads to; `None` while none is there.
#[cfg(not(target_arch = "wasm32"))]
fn leads_to(process: &impl DataHost, file: &Path) -> Option<PathBuf> {
    let folder = process.folders()?.projects();
    folder.join(file).canonicalize().ok()
}

#[cfg(target_arch = "wasm32")]
fn leads_to(_process: &impl DataHost, _file: &Path) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::{KEEPING_EXPORTS, NAMING, Out, command_of, from, opened, taken};
    use serde_json::json;
    use sw_actors::DataFrom;
    use ww_api::prelude::DeserializeShrinkWrapOwned;
    use ww_self::ApiBundleOwned;

    #[test]
    fn every_command_of_data_is_decided_on() {
        let mut api = <ApiBundleOwned as DeserializeShrinkWrapOwned>::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE)
            .expect("the bundle built into sw_api decodes");
        ww_self::generics::prepare(&mut api).expect("the generics of the bundle instantiate");
        let area = api.root.items.iter().find(|item| item.ident.as_str() == "data").expect("the area data");
        let level = area.get_as_level(&api).expect("an area's level is in the bundle");
        assert!(!level.items.is_empty());
        let mut all = Vec::new();
        for item in &level.items {
            let area = item.get_as_level(&api);
            let names = area.map_or_else(
                |_| vec![item.ident.to_string()],
                |area| area.items.iter().map(|inner| format!("{}.{}", item.ident, inner.ident)).collect(),
            );
            all.extend(names);
        }
        for name in &all {
            assert!(sw_actors::is_decided(name), "data.{name} needs a line in sw_actors::data");
        }
        for command in NAMING {
            assert!(all.iter().any(|name| name == command), "data.{command} is gone");
        }
    }

    #[test]
    fn a_call_names_what_it_takes_the_place_of() {
        let one = Some(vec!["data/gain".to_owned()]);
        let none: Option<Vec<String>> = Some(Vec::new());
        let new = |replace| json!({"new": {"path": "data/gain", "replace": replace}});
        let part = |is_last| json!({"part": {"path": "data/gain", "replace": true, "is_last": is_last}});
        for command in ["create", "create_whole", "derive", "import"] {
            assert_eq!(taken(command, &new(true)), one, "{command}");
            assert_eq!(taken(command, &new(false)), none, "{command}");
        }
        assert_eq!(taken("recipes.run", &new(true)), one);
        assert_eq!(taken("recipes.run", &new(false)), none);
        let each = |replace| {
            let tables = json!([{"place": "Project", "path": "data/a/scan"}, {"place": "Project", "path": "data/b/scan"}]);
            json!({"new": {"tables": tables, "path": "data/gain", "results": "data/each", "replace": replace}})
        };
        let all = ["data/gain", "data/each/scan", "data/each/scan 2"].map(str::to_owned).to_vec();
        assert_eq!(taken("recipes.run_each", &each(true)), Some(all));
        assert_eq!(taken("recipes.run_each", &each(false)), none);
        assert_eq!(taken("recipes.run_each", &new(true)), None, "it does not say its tables");
        let recipe = |replace| json!({"path": "data/gain", "recipe": {}, "replace": replace});
        assert_eq!(taken("recipes.put", &recipe(true)), one);
        assert_eq!(taken("recipes.put", &recipe(false)), none);
        assert_eq!(taken("put_file", &part(true)), one);
        assert_eq!(taken("put_file", &part(false)), none, "the parts before the last take no place");
        for command in ["set", "go_back"] {
            assert_eq!(taken(command, &json!({"path": "data/gain"})), one, "{command}");
        }
        assert_eq!(taken("remove", &json!({"paths": ["data/gain"]})), one);
        assert_eq!(taken("keep_on_pc", &json!({"paths": ["data/gain"], "replace": true})), one);
        assert_eq!(taken("keep_on_pc", &json!({"paths": ["data/gain"], "replace": false})), none);
        let entries = json!({"entries": [{"place": "Pc", "path": "data/gain"}], "replace": true});
        assert_eq!(taken("take_from_pc", &entries), one);
        let key = Some(vec!["settings/timeline.fold_lanes".to_owned()]);
        assert_eq!(taken("set_setting", &json!({"key": "timeline.fold_lanes", "value": null})), key);
        let exports = Some(vec!["settings/exports.groups".to_owned()]);
        assert_eq!(taken("set_setting", &json!({"settings": "{}"})), exports, "the exports name no key");
        for command in ["create", "put_file", "set", "remove", "keep_on_pc", "take_from_pc", "set_setting"] {
            assert_eq!(taken(command, &json!({})), None, "{command} says nothing");
        }
    }

    #[test]
    fn a_call_of_another_area_is_ruled_as_what_it_does() {
        assert_eq!(command_of("data.remove"), Some("remove"));
        assert_eq!(command_of("layouts.open_widget"), Some("open"));
        assert_eq!(command_of("session.history.revert"), Some("go_back"));
        assert_eq!(command_of(KEEPING_EXPORTS), Some("set_setting"));
        assert_eq!(taken("go_back", &json!({"entry": {"Fact": {}}})), None, "it may be a person's");
        assert_eq!(command_of("session.history.undo"), None, "the caller's own");
    }

    #[test]
    fn a_file_opened_is_told_from_a_table() {
        let entry = |path: &str| json!({"place": "Project", "path": path});
        assert_eq!(opened(&json!({"at": entry("files/notes.md")})), DataFrom::Kept);
        assert_eq!(opened(&json!({"at": entry("data/gain")})), DataFrom::NoFile);
        assert_eq!(opened(&json!({"at": 7, "source": {"Data": entry("files/notes.md")}})), DataFrom::Kept);
        assert_eq!(opened(&json!({"at": 7, "source": {"Track": 1}})), DataFrom::NoFile);
        assert_eq!(opened(&json!({"at": null, "source": null})), DataFrom::NoFile);
        assert_eq!(opened(&json!({"at": entry("elsewhere")})), DataFrom::Unknown);
        assert_eq!(opened(&json!({})), DataFrom::Unknown);
    }

    #[test]
    fn a_call_names_every_file_it_writes() {
        let entries = json!([{"place": "Project", "path": "files/a/.mcp.json"}, {"place": "Pc", "path": "data/gain"}]);
        let out = Out::of(&json!({"what": {"entries": entries, "to": "out"}})).expect("it says all");
        let within = [".mcp.json", "gain"].map(|name| std::path::Path::new("out").join(name).display().to_string());
        assert_eq!((out.to.as_str(), out.within), ("out", within.to_vec()));
        assert_eq!(Out::of(&json!({"what": {"to": "out"}})), None);
    }

    #[test]
    fn an_import_says_where_it_reads() {
        assert_eq!(from(&json!({"Disk": "/lab/run.csv"})), DataFrom::Disk);
        assert_eq!(from(&json!({"Kept": "files/run.csv"})), DataFrom::Kept);
        assert_eq!(from(&json!({"Text": "a,b"})), DataFrom::Text);
        assert_eq!(from(&json!("later")), DataFrom::Unknown);
    }
}

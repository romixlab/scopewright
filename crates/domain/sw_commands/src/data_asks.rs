//! The calls of `data` that ask the person first, as their setting says, and those the gate refuses (DATA-9).
//!
//! What each command counts as is [sw_actors::asks]'s to say. Here are the arguments it needs, read from the call.

use crate::gate::Args;
use crate::process::Process;
use serde_json::Value;
use std::path::{Path, PathBuf};
use sw_actors::{DataCall, DataFrom, DataReason, DataRules, Rights};
use sw_api_types::ActorKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;

/// The command that writes entries to disk.
pub(crate) const TAKING_OUT: &str = "data.take_out";

/// How a call is ruled as one on data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnData {
    /// As any other: it is none on data, a person's, or one the setting says nothing of.
    AsAny,
    /// It asks the person first.
    Asks(DataReason),
    /// The setting asks nothing, and stands in for the built-in policy.
    Settled,
}

impl OnData {
    /// What decides the call, where `by_itself` would.
    pub(crate) fn rights(self, by_itself: Rights) -> Rights {
        match (self, by_itself) {
            (Self::Asks(_), Rights::Policy) => Rights::Asks,
            (Self::Settled, Rights::Policy) => Rights::Settled,
            _ => by_itself,
        }
    }
}

/// How the call at `path` of the caller of `cx`, with the arguments `args`, is ruled as one on data.
///
/// # Errors
///
/// Why it is refused, whatever the policy says: the caller is on another PC and the call names a path of this one, or it
/// takes data out to where the caller may not write.
pub(crate) fn ruled(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Result<OnData, String> {
    let Some(command) = path.strip_prefix("data.") else {
        return Ok(OnData::AsAny);
    };
    // An unknown caller is refused by the actors.
    let kind = process.actors.me(connection(cx)).map_or(ActorKind::Person, |me| me.kind);
    if kind == ActorKind::Person {
        return Ok(OnData::AsAny);
    }
    let rules = *locked(&process.data_rules);
    let is_far = process.actors.is_far(connection(cx));
    let is_out = path == TAKING_OUT;
    let read = if is_far || is_out || rules != DataRules::default() {
        Read::of(command, args)
    } else {
        Read::default()
    };
    let call = DataCall { command, made_by: &read.made_by, from: read.from };
    if let Some(why) = is_far.then(|| sw_actors::refused_far(call)).flatten() {
        return Err(why.to_string());
    }
    if is_out {
        let Some(to) = &read.to else {
            // What it writes cannot be told: a person sees that and can only refuse.
            return Ok(OnData::Asks(DataReason::TakesOut));
        };
        may_write(process, cx, to)?;
    }
    Ok(match sw_actors::asks(call, rules, kind) {
        Some(reason) => OnData::Asks(reason),
        None if sw_actors::is_settled(command) => OnData::Settled,
        None => OnData::AsAny,
    })
}

/// What a call says of itself.
#[derive(Debug, Default)]
struct Read {
    made_by: Vec<ActorKind>,
    from: DataFrom,
    /// Where data is taken out to.
    to: Option<String>,
}

impl Read {
    /// What `args` of the call `command` say; what cannot be read counts as a person's entry and a file on disk.
    fn of(command: &str, args: &Args<'_>) -> Self {
        if !NAMING.contains(&command) {
            return Self::default();
        }
        let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
        let args = args.as_ref();
        let taken = args.and_then(|args| taken(command, args));
        // `data.import` holds its source in `new`, `data.preview_import` beside its choices.
        let source = args.and_then(|args| args.get("new").unwrap_or(args).get("from"));
        // TODO(DATA-9): give the maker of each entry there, a folder as all it holds, and nothing where none is; of the
        // project, and for `keep_on_pc` of this PC. Until then each counts as a person's.
        let makers = taken.map_or_else(|| vec![None], |paths| paths.iter().map(|_path| None).collect());
        Self {
            made_by: sw_actors::makers(makers),
            from: source.map_or(DataFrom::Unknown, from),
            to: args.and_then(|args| args.get("what")?.get("to")?.as_str()).map(str::to_owned),
        }
    }
}

/// The commands whose arguments decide how they are ruled.
const NAMING: [&str; 13] = [
    "create",
    "put_file",
    "set",
    "remove",
    "derive",
    "preview_import",
    "import",
    "go_back",
    "take_out",
    "keep_on_pc",
    "take_from_pc",
    "bring_in_old",
    "set_setting",
];

/// Where an import reads: the variant of `ImportFrom`.
fn from(source: &Value) -> DataFrom {
    let variants = [("Disk", DataFrom::Disk), ("Kept", DataFrom::Kept), ("Text", DataFrom::Text)];
    let found = variants.into_iter().find(|(name, _)| source.get(name).is_some());
    found.map_or(DataFrom::Unknown, |(_, from)| from)
}

/// The paths of the entries whose place the call `command` with `args` takes, or that it removes; `None` when they do not
/// say.
fn taken(command: &str, args: &Value) -> Option<Vec<String>> {
    let text = |of: &Value, name: &str| of.get(name)?.as_str().map(str::to_owned);
    let flag = |of: &Value, name: &str| of.get(name)?.as_bool();
    let when = |is_so: bool, paths: Option<Vec<String>>| if is_so { paths } else { Some(Vec::new()) };
    let list = |name: &str| -> Option<Vec<String>> {
        let paths = args.get(name)?.as_array()?.iter();
        paths.map(|path| path.as_str().map(str::to_owned)).collect()
    };
    match command {
        "create" | "derive" | "import" => {
            let new = args.get("new")?;
            when(flag(new, "replace")?, text(new, "path").map(|path| vec![path]))
        }
        "put_file" => {
            // The last part puts the file in its place.
            let part = args.get("part")?;
            when(flag(part, "replace")? && flag(part, "is_last")?, text(part, "path").map(|path| vec![path]))
        }
        "set" | "go_back" => Some(vec![text(args, "path")?]),
        "remove" => list("paths"),
        "keep_on_pc" => when(flag(args, "replace")?, list("paths")),
        "take_from_pc" => {
            let paths = || -> Option<Vec<String>> {
                let entries = args.get("entries")?.as_array()?.iter();
                entries.map(|entry| text(entry, "path")).collect()
            };
            when(flag(args, "replace")?, paths())
        }
        "set_setting" => Some(vec![format!("settings/{}", text(args, "key")?)]),
        // An import that only shows, a file on disk, and old items, which go to free places.
        _ => Some(Vec::new()),
    }
}

/// Refuses `to` where the caller of `cx`, who is no person, may not write.
#[cfg(not(target_arch = "wasm32"))]
fn may_write(process: &Process, cx: &CallContext, to: &str) -> Result<(), String> {
    use sw_actors::PathRefused::{Absolute, Escapes, ParentDir};
    let Some(folder) = locked(&process.folders).as_ref().map(sw_paths::Folders::projects) else {
        return Ok(());
    };
    let reach = (process.actors.reach_of(connection(cx)), sw_actors::Access::Write);
    match sw_actors::confine(ActorKind::Agent, reach, &folder, to) {
        Err(why @ (Absolute | ParentDir | Escapes)) => Err(why.to_string()),
        // A folder that is not there yet is the command's to make or to name.
        Ok(_) | Err(_) => Ok(()),
    }
}

/// The browser writes no files by path.
#[cfg(target_arch = "wasm32")]
fn may_write(_process: &Process, _cx: &CallContext, _to: &str) -> Result<(), String> {
    Ok(())
}

/// The files that agents follow as instructions among those the call of [TAKING_OUT] with `args` writes, for a caller who is
/// no person: the file it names, or in the folder it names each entry under its own name.
pub(crate) fn instructions(process: &Process, cx: &CallContext, args: &Args<'_>) -> Vec<String> {
    if process.is_person(connection(cx)) {
        return Vec::new();
    }
    let args = args.whole().and_then(|args| serde_json::from_str::<Value>(args).ok());
    // Arguments that cannot be read ask by themselves, in [ruled].
    let Some(what) = args.as_ref().and_then(|args| args.get("what")) else {
        return Vec::new();
    };
    let Some(to) = what.get("to").and_then(Value::as_str).map(Path::new) else {
        return Vec::new();
    };
    let entries = what.get("entries").and_then(Value::as_array).into_iter().flatten();
    let paths = entries.filter_map(|entry| entry.get("path")?.as_str());
    let within = paths.filter_map(|path| Some(to.join(Path::new(path).file_name()?)));
    let files = core::iter::once(to.to_owned()).chain(within).filter(|file| follows(process, file));
    files.map(|file| file.display().to_string()).collect()
}

/// Whether agents follow `file` as instructions by its name, or by that of what a link there leads to.
fn follows(process: &Process, file: &Path) -> bool {
    sw_agent::is_instructions(file) || leads_to(process, file).is_some_and(|real| sw_agent::is_instructions(&real))
}

/// The file that `file`, a relative one in the projects folder, leads to; `None` while none is there.
#[cfg(not(target_arch = "wasm32"))]
fn leads_to(process: &Process, file: &Path) -> Option<PathBuf> {
    let folder = locked(&process.folders).as_ref()?.projects();
    folder.join(file).canonicalize().ok()
}

#[cfg(target_arch = "wasm32")]
fn leads_to(_process: &Process, _file: &Path) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::{NAMING, from, taken};
    use serde_json::json;
    use sw_actors::DataFrom;

    #[test]
    fn every_command_of_data_is_decided_on() {
        let api = crate::api();
        let area = api.root.items.iter().find(|item| item.ident.as_str() == "data").expect("the area data");
        let level = area.get_as_level(&api).expect("an area's level is in the bundle");
        assert!(!level.items.is_empty());
        for item in &level.items {
            assert!(sw_actors::is_decided(&item.ident), "data.{} needs a line in sw_actors::data", item.ident);
        }
        for command in NAMING {
            assert!(level.items.iter().any(|item| item.ident.as_str() == command), "data.{command} is gone");
        }
    }

    #[test]
    fn a_call_names_what_it_takes_the_place_of() {
        let one = Some(vec!["data/gain".to_owned()]);
        let none: Option<Vec<String>> = Some(Vec::new());
        let new = |replace| json!({"new": {"path": "data/gain", "replace": replace}});
        let part = |is_last| json!({"part": {"path": "data/gain", "replace": true, "is_last": is_last}});
        for command in ["create", "derive", "import"] {
            assert_eq!(taken(command, &new(true)), one, "{command}");
            assert_eq!(taken(command, &new(false)), none, "{command}");
        }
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
        for command in ["create", "put_file", "set", "remove", "keep_on_pc", "take_from_pc", "set_setting"] {
            assert_eq!(taken(command, &json!({})), None, "{command} says nothing");
        }
    }

    #[test]
    fn an_import_says_where_it_reads() {
        assert_eq!(from(&json!({"Disk": "/lab/run.csv"})), DataFrom::Disk);
        assert_eq!(from(&json!({"Kept": "files/run.csv"})), DataFrom::Kept);
        assert_eq!(from(&json!({"Text": "a,b"})), DataFrom::Text);
        assert_eq!(from(&json!("later")), DataFrom::Unknown);
    }
}

//! The files of this PC that calls read for agents on another PC, their scripts and any script that holds text of theirs
//! (AI-32): one outside the app's folders asks the person first, whatever `agents.read_anywhere` lets an agent of this PC do.
//!
//! The gate finds the file a call names, its links resolved, and asks about that one ([asked]). The command then takes
//! what the gate judged ([given]) and never resolves the path anew. A command that the gate does not know here gets no
//! file outside the folders. Whether the file exists is said neither by the question nor by a refusal: a missing one asks
//! too.

use crate::process::Process;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::PathBuf;
use wire_weaver::CallContext;

/// Most files kept for calls on their way to their commands; one more drops the oldest, whose command then gets none.
const LEAVES_MAX: usize = 256;

/// The commands that read a file of this PC by its path, and where its arguments hold the path: the keys that lead to it.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page reads no file by its path"))]
const READING: [(&str, &[&str]); 13] = [
    (OPENING, &["path"]),
    ("session.tapes.open_sound", &["path"]),
    ("session.tapes.open_file", &["path"]),
    ("session.tapes.open_file_onto", &["path"]),
    ("session.tapes.file_time", &["path"]),
    ("session.tapes.onto_tracks", &["path"]),
    ("layouts.import", &["path"]),
    ("data.preview_import", &["from", "Disk"]),
    ("data.import", &["new", "from", "Disk"]),
    ("charts.read", CHART),
    ("charts.draw", CHART),
    ("charts.open", CHART),
    ("charts.set", CHART),
];

/// Where a command holds the description of a chart, a text that names the files its numbers come from.
const CHART: &[&str] = &["chart", "json"];

/// The command that opens a project, whose path may leave out the extension.
const OPENING: &str = "session.open";

/// The file outside the app's folders that a call reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    /// The path as the call names it.
    named: String,
    /// The file that is, its links resolved.
    pub(crate) file: PathBuf,
}

/// The files the calls that run may read, from the gate to their commands, the oldest first.
#[derive(Debug, Default)]
pub(crate) struct Leaves(VecDeque<(Caller, Reading)>);

/// The connection a call came on, and its trace.
type Caller = (u32, Option<[u8; 16]>);

#[cfg(not(target_arch = "wasm32"))]
fn caller(cx: &CallContext) -> Caller {
    (cx.connection.0, cx.trace.map(|trace| trace.trace_id.0))
}

impl Leaves {
    /// Lets the call of `cx` read the file of `reading`.
    pub(crate) fn put(&mut self, cx: Caller, reading: Reading) {
        if self.0.len() >= LEAVES_MAX {
            self.0.pop_front();
        }
        self.0.push_back((cx, reading));
    }

    /// The file the call of `cx` may read where it names `path`; taken out. The newest of several.
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page reads no file by its path"))]
    fn take(&mut self, cx: Caller, path: &str) -> Option<PathBuf> {
        let at = self.0.iter().rposition(|(by, reading)| *by == cx && reading.named == path)?;
        self.0.remove(at).map(|(_, reading)| reading.file)
    }
}

/// Notes that the call of `connection` and `trace` may read the file of `reading`.
pub(crate) fn lets(process: &Process, cx: Caller, reading: Option<Reading>) {
    if let Some(reading) = reading {
        sw_session_host::lock::locked(&process.far_reads).put(cx, reading);
    }
}

/// The text at `keys` of `args`.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page reads no file by its path"))]
fn text_at(args: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().try_fold(args, |of, key| of.get(key))?.as_str().map(str::to_owned)
}

/// The files that the description `chart` of a chart names, each once, in its order.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page reads no file by its path"))]
fn files_of(chart: &str) -> Vec<String> {
    fn collect(value: &Value, files: &mut Vec<String>) {
        match value {
            Value::Array(all) => all.iter().for_each(|value| collect(value, files)),
            Value::Object(fields) => {
                for (key, value) in fields {
                    match value {
                        Value::String(name) if ["csv", "file"].contains(&key.as_str()) && !files.contains(name) => files.push(name.clone()),
                        _ => collect(value, files),
                    }
                }
            }
            _ => {}
        }
    }
    let mut files = Vec::new();
    if let Ok(chart) = serde_json::from_str(chart) {
        collect(&chart, &mut files);
    }
    files
}

#[cfg(not(target_arch = "wasm32"))]
mod on_disk {
    use super::{CHART, OPENING, READING, Reading, caller, files_of, text_at};
    use crate::gate::Args;
    use crate::process::Process;
    use crate::project;
    use std::path::{Path, PathBuf};
    use sw_actors::{Access, Place};
    use sw_api_types::ActorKind;
    use sw_paths::Folders;
    use sw_session_host::calls::connection;
    use sw_session_host::lock::locked;
    use wire_weaver::CallContext;

    /// The file outside the app's folders that the call at `path` of the caller of `cx`, an agent on another PC or a
    /// script of its text, reads by its arguments `args`. `None` for any other caller and file, and for one the command refuses by
    /// itself: an agent may not read it, or `args` do not say it. Of the files a chart names the first one outside: a call
    /// reads one such file, the command gets no other.
    pub(crate) fn asked(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Option<Reading> {
        let (_, keys) = READING.iter().find(|(command, _)| *command == path)?;
        if !process.actors.is_far(connection(cx)) {
            return None;
        }
        let args: serde_json::Value = serde_json::from_str(&args.full()?).ok()?;
        let text = text_at(&args, keys)?;
        let folders = locked(&process.folders).clone()?;
        let named = if *keys == CHART { files_of(&text) } else { vec![text] };
        named.into_iter().find_map(|named| {
            let file = named_by(process, &folders, (path, &named))?;
            match judged(process, &folders, &file) {
                Place::Inside(_) => None,
                Place::Outside(file) => Some(Reading { named, file }),
            }
        })
    }

    /// The file that the command at `path` finds where its caller, who is no person, names `named`; `None` where it refuses.
    fn named_by(process: &Process, folders: &Folders, (path, named): (&str, &str)) -> Option<PathBuf> {
        let reach = (process.actors.reach(), Access::Read);
        // one that does not resolve counts as open to agents: it is asked about all the same, as its refusal would tell what
        // is there
        let extension = match path {
            OPENING => Some(project::EXTENSION),
            "charts.open" | "charts.set" => Some(sw_charts::NETWORK_EXTENSION),
            _ if path.starts_with("charts.") => Some(sw_charts::TABLE_EXTENSION),
            _ => None,
        };
        if let Some(extension) = extension {
            let named = (named, extension);
            let file = project::confined_file((ActorKind::Agent, reach), &folders.projects(), named).ok()?;
            let is_closed = sw_export_programs::is_the_persons(folders, &file).unwrap_or(false);
            return (!is_closed).then_some(file);
        }
        let folder = match path {
            "layouts.import" => folders.layouts(),
            _ if path.starts_with("data.") => folders.imports(),
            _ => sw_sound_commands::sound::folder_of(folders, reach.0, named),
        };
        let file = sw_actors::confine(ActorKind::Agent, reach, &folder, named).ok()?;
        let is_closed = sw_export_programs::closed(folders, &file) && sw_actors::resolved(&file).is_ok();
        (!is_closed).then_some(file)
    }

    /// The file that the call at `path` of the caller of `cx`, an agent on another PC, would read where it names `named`: for the
    /// question alone, never to open it. `None` for any other caller too.
    pub(crate) fn meant(process: &Process, cx: &CallContext, (path, named): (&str, &str)) -> Option<PathBuf> {
        if !process.actors.is_far(connection(cx)) {
            return None;
        }
        let folders = locked(&process.folders).clone()?;
        named_by(process, &folders, (path, named))
    }

    /// Where `file` leads: a project that is open counts as inside.
    fn judged(process: &Process, folders: &Folders, file: &Path) -> Place {
        match sw_actors::leads_to(&own(folders), file) {
            Place::Outside(file) if is_open(process, &file) => Place::Inside(file),
            place => place,
        }
    }

    /// The app's folders whose files an agent on another PC reads unasked. The app's root holds more than these.
    fn own(folders: &Folders) -> Vec<PathBuf> {
        vec![folders.projects(), folders.sounds(), folders.imports(), folders.layouts()]
    }

    fn is_open(process: &Process, file: &Path) -> bool {
        let sessions = process.sessions().into_iter();
        sessions
            .into_iter()
            .any(|session| locked(&session.project).as_ref().is_some_and(|project| project.holds(file)))
    }

    /// The file that the command of the caller of `cx` reads, who names it `path` and may read `file`: that one for a person
    /// and an agent of this PC. For one of another PC the one the gate judged; `None` where nobody was asked about it, or
    /// where a link leads elsewhere by now.
    pub(crate) fn given(process: &Process, cx: &CallContext, path: &str, file: PathBuf) -> Option<PathBuf> {
        if !process.actors.is_far(connection(cx)) {
            return Some(file);
        }
        let left = locked(&process.far_reads).take(caller(cx), path);
        if let Some(file) = left {
            return sw_actors::resolved(&file).is_ok_and(|real| real == file).then_some(file);
        }
        let folders = locked(&process.folders).clone()?;
        match judged(process, &folders, &file) {
            Place::Inside(file) => Some(file),
            Place::Outside(_) => None,
        }
    }

    /// The places the projects must lie in that one opened for the caller of `cx`, an agent on another PC, refers to: the
    /// app's folders and the projects that are open. `None` where it need not ask, as everyone else.
    pub(crate) fn references_in(process: &Process, folders: &Folders, cx: &CallContext) -> Option<Vec<PathBuf>> {
        if !process.actors.asks_to_read(connection(cx)) {
            return None;
        }
        let open = |session: std::sync::Arc<crate::state::Session>| locked(&session.project).as_ref()?.saved_file().map(Path::to_path_buf);
        Some(own(folders).into_iter().chain(process.sessions().into_iter().filter_map(open)).collect())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use on_disk::{asked, given, meant, references_in};

/// A page of the web reads no file by its path.
#[cfg(target_arch = "wasm32")]
pub(crate) const fn asked(_process: &Process, _cx: &CallContext, _call: (&str, &crate::gate::Args<'_>)) -> Option<Reading> {
    None
}

/// See [asked].
#[cfg(target_arch = "wasm32")]
pub(crate) fn given(_process: &Process, _cx: &CallContext, _path: &str, file: PathBuf) -> Option<PathBuf> {
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::{Leaves, READING, Reading, files_of, text_at};
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned, FieldsOwned, GenericArgOwned, TypeLocationOwned, TypeOwned};

    #[test]
    fn every_command_that_reads_a_file_is_one_of_the_api() {
        let api = crate::api();
        for (path, keys) in READING {
            let mut level = &api.root;
            for name in path.split('.') {
                let item = level.items.iter().find(|item| item.ident.as_str() == name);
                let item = item.unwrap_or_else(|| panic!("{path} is gone"));
                level = item.get_as_level(&api).unwrap_or(level);
            }
            assert!(!keys.is_empty(), "{path}");
        }
    }

    /// The commands that take the path of a file and read none of this PC for their caller, each with the reason.
    const OTHERS: [(&str, &str); 13] = [
        ("capture.ask", "its question names tracks of the open project"),
        ("data.attach", "not built: once it reads a folder it has to ask"),
        ("data.take_out", "writes, in the projects folder alone"),
        ("layouts.export", "writes, in the layouts folder alone"),
        ("picture.save", "writes, in the projects folder alone"),
        ("picture.video.save", "writes, in the projects folder alone"),
        ("reports.open", "for persons alone"),
        ("reports.save", "for persons alone"),
        ("scripts.leave_on", "the path of a command"),
        ("session.discard_untitled", "removes a project the app itself lists"),
        ("session.exports.start", "writes, in the projects folder alone"),
        ("session.exports.targets", "names files in the projects folder alone"),
        ("session.project.save_as", "writes, in the projects folder alone"),
    ];

    /// Whether `ty`, held under `name`, holds the path of a file: one of the types for it, or a text called so. `seen` are the
    /// types looked into already.
    fn holds_path(api: &ApiBundleOwned, (name, ty): (&str, &TypeOwned), seen: &mut BTreeSet<u32>) -> bool {
        let mut out_of_line = |at: u32, name: &str| {
            let index = usize::try_from(at).expect("an index");
            let TypeLocationOwned::InLine { ty, .. } = &api.types[index] else {
                panic!("{name}: a type is left out")
            };
            seen.insert(at) && holds_path(api, (name, ty), seen)
        };
        match ty {
            TypeOwned::String => ["path", "file", "folder"].iter().any(|word| name.contains(word)),
            TypeOwned::OutOfLine { type_idx } => out_of_line(type_idx.0, name),
            TypeOwned::Instance { type_idx, args } => {
                let is_held = out_of_line(type_idx.0, name);
                is_held || args.iter().any(|arg| matches!(arg, GenericArgOwned::Type(ty) if holds_path(api, (name, ty), seen)))
            }
            TypeOwned::Vec(ty)
            | TypeOwned::Array { ty, .. }
            | TypeOwned::MaxLen { ty, .. }
            | TypeOwned::Option { some_ty: ty }
            | TypeOwned::Box(ty) => holds_path(api, (name, ty), seen),
            TypeOwned::Tuple(all) => all.iter().any(|ty| holds_path(api, (name, ty), seen)),
            TypeOwned::Struct(of) if ["FilePath", "ProjectPath"].contains(&of.ident.as_str()) => true,
            // in the project's data, and of a source in the API of its device
            TypeOwned::Struct(of) if ["DataPath", "SourceRef"].contains(&of.ident.as_str()) => false,
            // a text of JSON may name files too
            TypeOwned::Struct(of) if of.ident.as_str() == "JsonText" => true,
            TypeOwned::Struct(of) => in_fields(api, &of.fields, name, seen),
            TypeOwned::Enum(of) => of.variants.iter().any(|variant| in_fields(api, &variant.fields, &variant.ident, seen)),
            _ => false,
        }
    }

    fn in_fields(api: &ApiBundleOwned, fields: &FieldsOwned, name: &str, seen: &mut BTreeSet<u32>) -> bool {
        match fields {
            FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields) => fields
                .iter()
                .any(|field| holds_path(api, (field.ident.as_deref().unwrap_or(name), &field.ty), seen)),
            FieldsOwned::Unit => false,
        }
    }

    /// Adds to `found` the commands below `level` whose arguments hold the path of a file.
    fn with_paths(api: &ApiBundleOwned, (level, prefix): (&ApiLevelOwned, &str), found: &mut BTreeSet<String>) {
        for item in &level.items {
            let path = format!("{prefix}{}", item.ident);
            match &item.kind {
                ApiItemKindOwned::Trait { .. } => {
                    let below = item.get_as_level(api).expect("an area's level is in the bundle");
                    with_paths(api, (below, &format!("{path}.")), found);
                }
                ApiItemKindOwned::Method { args, .. }
                    if args.iter().any(|arg| holds_path(api, (&arg.ident, &arg.ty), &mut BTreeSet::new())) =>
                {
                    found.insert(path);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn every_command_with_the_path_of_a_file_is_decided_on() {
        let (api, mut found) = (crate::api(), BTreeSet::new());
        with_paths(&api, (&api.root, ""), &mut found);
        let decided = READING.iter().map(|(path, _)| *path).chain(OTHERS.iter().map(|(path, _)| *path));
        let decided: BTreeSet<String> = decided.map(str::to_owned).collect();
        assert_eq!(found, decided, "a new command either asks for the file it reads, or says here why it need not");
    }

    #[test]
    fn a_script_is_told_to_read_by_the_same_commands() {
        let of = |paths: &[&str]| paths.iter().map(|path| (*path).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(of(&READING.map(|(path, _)| path)), of(&sw_script::effects::READING_FILES));
    }

    #[test]
    fn a_path_is_found_where_its_command_holds_it() {
        let import = json!({"new": {"from": {"Disk": "/lab/run.csv"}, "path": "data/run"}});
        assert_eq!(text_at(&import, &["new", "from", "Disk"]).as_deref(), Some("/lab/run.csv"));
        assert_eq!(text_at(&json!({"from": {"Kept": "files/run.csv"}}), &["from", "Disk"]), None);
    }

    #[test]
    fn a_chart_names_its_files_wherever_they_stand() {
        let chart = json!({
            "data": [{"csv": "/lab/run.csv"}, {"csv": "iv.csv"}, {"csv": "iv.csv"}],
            "input": {"network": {"file": "/lab/filter.s2p"}},
            "title": "csv",
        });
        assert_eq!(files_of(&chart.to_string()), ["/lab/run.csv", "iv.csv", "/lab/filter.s2p"]);
        assert!(files_of("{").is_empty());
    }

    #[test]
    fn a_file_is_given_once_to_the_call_that_asked() {
        let mut leaves = Leaves::default();
        let reading = |file: &str| Reading { named: "/lab/link".to_owned(), file: PathBuf::from(file) };
        leaves.put((4, None), reading("/lab/run.csv"));
        assert_eq!(leaves.take((5, None), "/lab/link"), None, "of another caller");
        assert_eq!(leaves.take((4, Some([1; 16])), "/lab/link"), None, "of another call");
        assert_eq!(leaves.take((4, None), "/lab/other"), None, "of another path");
        assert_eq!(leaves.take((4, None), "/lab/link"), Some(PathBuf::from("/lab/run.csv")));
        assert_eq!(leaves.take((4, None), "/lab/link"), None);
        for _ in 0..=super::LEAVES_MAX {
            leaves.put((4, None), reading("/lab/run.csv"));
        }
        assert_eq!(leaves.0.len(), super::LEAVES_MAX);
    }
}

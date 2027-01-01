//! The closed list of commands of a script that runs without a click: the start page (SCR-13).
//!
//! [check] holds at each call, by the ids of the call and its arguments, not by the text: a name the script builds while
//! it runs is held to the same list. [findings] tells the author beforehand what will be refused, and why. A command that
//! is not listed is refused, so a new one is too, until somebody has read what it does and listed it.

use crate::language::{Checked, Named, Noted};
use crate::table::Table;
use serde_json::Value as Json;
use sw_script_api::Severity;
use wire_weaver::by_path::PathOp;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ArgumentOwned, ValueOwned};

/// Where the devices' own commands lie.
const DEVICES: &str = "devices";

/// The commands a script may call without a click, by name: they reach the tracks, the view, the built-in analyses and
/// the tiles of its own stage.
///
/// None takes a path, keeps anything, or asks a port of the app.
pub const UNASKED: &[&str] = &[
    "capture.append",
    "capture.append_frames",
    "capture.append_levels",
    "capture.append_samples",
    "capture.create_block_tracks",
    "capture.create_tracks",
    "capture.finish",
    "capture.tracks",
    "layouts.close_widget",
    "layouts.open_widget",
    "layouts.reveal",
    "layouts.set_xy_grid",
    "layouts.set_xy_screen",
    "layouts.set_xy_tube",
    "layouts.tiles.arrange",
    "layouts.tiles.get",
    "layouts.widgets",
    "session.analyses.drop",
    "session.analyses.list",
    "session.analyses.start",
    "view.get",
    "view.glide",
    "view.pause",
    "view.play",
    "view.set_cursor",
    "view.show",
];

/// A small start page: one curve in an XY view. The shipped one is [START_PAGE](crate::shipped::START_PAGE).
pub const SAMPLE: &str = include_str!("start_sample.rhai");

/// The kinds of widgets that draw tracks and nothing else.
pub const WIDGETS: &[&str] = &["chart", "timeline", "xy-view"];

/// The built-in analyses. One that is a script is not among them.
const ANALYSES: &[&str] = &[
    "BurstGroups",
    "Bursts",
    "Filter",
    "HeatMap",
    "Operator",
    "Packets",
    "Rate",
    "Spectrogram",
];

/// What may be done with tiles inside the page. Popping one out opens a window, which is not among them.
const TILE_STEPS: &[&str] = &["Enlarge", "Front", "Move", "PutBack", "Shares"];

/// The reason for whatever has none of its own.
const NOT_LISTED: &str = "it is not on the list for start pages";
/// What the author reads of a call whose name the script builds while it runs.
const NOT_NAMED: &str = "this command cannot be named here: it is refused when it is not on the list for start pages";

/// Whether the call `op` of the command `ids` lead to in `api` may be made without a click.
///
/// # Errors
///
/// Which command is refused, and why.
pub fn check(api: &ApiBundleOwned, ids: &[u32], op: &PathOp) -> Result<(), String> {
    let of_a_device = |id| api.root.items.iter().any(|item| item.id.0 == id && item.ident == DEVICES);
    if ids.first().copied().is_some_and(of_a_device) {
        return Err(refused("a command of a device", reason(DEVICES)));
    }
    let chain = api.item_chain(ids).filter(|chain| !chain.is_empty());
    let chain = chain.ok_or_else(|| refused("a command this app does not know", NOT_LISTED))?;
    let names: Vec<&str> = chain.iter().map(|(item, _)| item.ident.as_str()).collect();
    let name = names.join(".");
    if !UNASKED.contains(&name.as_str()) {
        return Err(refused(&format!("`{name}`"), reason(&name)));
    }
    // each command listed is a method; anything else that reaches it is of a later version
    let (PathOp::Call(bytes), Some((item, _))) = (op, chain.last()) else {
        return Err(refused(&format!("`{name}`"), NOT_LISTED));
    };
    let ApiItemKindOwned::Method { args: params, .. } = &item.kind else {
        return Err(refused(&format!("`{name}`"), NOT_LISTED));
    };
    let Some(wrong) = looked_into(&name) else { return Ok(()) };
    let args = read(api, &name, (bytes, params))?;
    wrong(&args).map_or(Ok(()), |why| Err(refused(&format!("`{name}`"), why)))
}

/// The name of the command `ids` lead to in `api`, such as `view.show`; empty when they lead to none.
#[must_use]
pub fn name_of(api: &ApiBundleOwned, ids: &[u32]) -> String {
    let chain = api.item_chain(ids).unwrap_or_default();
    let names: Vec<&str> = chain.iter().map(|(item, _)| item.ident.as_str()).collect();
    names.join(".")
}

/// The arguments of the call `op` of the command `ids` lead to in `api`, by their names.
///
/// # Errors
///
/// It is no call of a method, or its arguments are not those the method takes.
pub fn args_of(api: &ApiBundleOwned, ids: &[u32], op: &PathOp) -> Result<Json, String> {
    let chain = api.item_chain(ids).unwrap_or_default();
    let kind = chain.last().map(|(item, _)| &item.kind);
    let (PathOp::Call(bytes), Some(ApiItemKindOwned::Method { args: params, .. })) = (op, kind) else {
        return Err("only a call has arguments".to_owned());
    };
    read(api, &name_of(api, ids), (bytes, params))
}

/// The arguments `bytes` of the command `name`, which takes `params`.
fn read(api: &ApiBundleOwned, name: &str, (bytes, params): (&[u8], &[ArgumentOwned])) -> Result<Json, String> {
    let read = ValueOwned::des_args_dyn(bytes, params, api).map_err(|error| error.to_string());
    let read = read.and_then(|values| ww_json::Codec::new(api).args_to_json(&values, params).map_err(|error| error.to_string()));
    read.map_err(|error| format!("`{name}` is refused on a start page: its arguments cannot be read: {error}"))
}

/// What a start page may not do with a command although it is listed.
type Wrong = fn(&Json) -> Option<&'static str>;

/// The rule about the arguments of the listed command `name`.
fn looked_into(name: &str) -> Option<Wrong> {
    match name {
        "layouts.open_widget" => Some(|args| {
            let kind = args.get("kind").and_then(Json::as_str);
            (!kind.is_some_and(|kind| WIDGETS.contains(&kind))).then_some("it opens only a timeline, an XY view or a chart")
        }),
        "session.analyses.start" => Some(|args| {
            let kind = args.get("settings").and_then(variant);
            (!kind.is_some_and(|kind| ANALYSES.contains(&kind))).then_some("it starts only the built-in analyses, no script")
        }),
        "layouts.tiles.arrange" => Some(|args| {
            let steps = args.get("steps").and_then(Json::as_array);
            let is_inside = |step: &Json| variant(step).is_some_and(|step| TILE_STEPS.contains(&step));
            (!steps.is_some_and(|steps| steps.iter().all(is_inside))).then_some("its tiles stay inside the start page")
        }),
        _ => None,
    }
}

/// The name of the variant `json` holds.
fn variant(json: &Json) -> Option<&str> {
    match json {
        Json::String(name) => Some(name),
        Json::Object(fields) if fields.len() == 1 => fields.keys().next().map(String::as_str),
        _ => None,
    }
}

fn refused(what: &str, why: &str) -> String {
    format!("{what} is refused on a start page: {why}")
}

/// Why the command `name`, a path from the root of the app's commands, is not on the list.
fn reason(name: &str) -> &'static str {
    let (area, rest) = name.split_once('.').unwrap_or((name, ""));
    match (area, rest) {
        (DEVICES | "devices_keys" | "hub" | "firmware" | "panels", _) => "it reaches a device",
        ("updates" | "reports" | "share", _) => "it reaches the network",
        ("traffic", _) => "it records from this PC's network",
        ("actors", _) => "it reaches agents or permissions",
        ("scripts", _) => "it reaches other scripts",
        ("data" | "library" | "picture", _)
        | ("capture", "save_span")
        | ("layouts", "load" | "save" | "replace" | "rename" | "delete" | "export" | "import") => "it reads or writes a file",
        ("capture", "record" | "stop") => "it records from a device or a microphone",
        ("session", "open" | "attach" | "new" | "list" | "demo" | "tab" | "compare" | "similar" | "recent" | "untitled") => {
            "it reaches another project"
        }
        ("session", rest) => reason_in_session(rest),
        _ => NOT_LISTED,
    }
}

/// [reason] of the command `rest` of the session's own.
fn reason_in_session(rest: &str) -> &'static str {
    match rest.split('.').next() {
        Some("project" | "exports" | "tapes" | "open_projects_folder" | "discard_untitled") => "it reads or writes a file",
        Some("sources" | "inputs") => "it records from a device or a microphone",
        _ => NOT_LISTED,
    }
}

/// What stands against the script `checked` as a start page, with the commands of `table`: each command it names that is
/// refused, with the reason, and each it does not name.
///
/// This helps the author. What holds is [check].
#[must_use]
pub fn findings(checked: &Checked, table: &Table) -> Vec<Noted> {
    checked.calls.iter().filter_map(|call| finding(call, table)).collect()
}

fn finding(call: &Named, table: &Table) -> Option<Noted> {
    let Some(path) = &call.path else {
        return Some(Noted {
            severity: Severity::Warning,
            at: Some(call.at),
            message: NOT_NAMED.to_owned(),
        });
    };
    let command = table.command(path);
    let is_of_device = command.is_none_or(|command| command.is_of_device);
    let name = command.map_or(path.as_str(), |command| command.path.as_str());
    if !is_of_device && UNASKED.contains(&name) {
        return None;
    }
    // a name the app does not know is most often a role of a device that is not connected
    let is_app = APP_AREAS.contains(&name.split('.').next().unwrap_or_default());
    let why = if is_of_device && !is_app { reason(DEVICES) } else { reason(name) };
    Some(Noted {
        severity: Severity::Error,
        at: Some(call.at),
        message: refused(&format!("`{path}`"), why),
    })
}

/// The areas of the app's own commands.
const APP_AREAS: &[&str] = &[
    "actors",
    "areas",
    "camera",
    "capture",
    "charts",
    "data",
    "devices_keys",
    "firmware",
    "hub",
    "layouts",
    "library",
    "net",
    "panels",
    "picture",
    "poses",
    "reports",
    "scripts",
    "session",
    "share",
    "traffic",
    "updates",
    "view",
];

#[cfg(test)]
mod tests {
    use super::{APP_AREAS, NOT_NAMED, UNASKED, check, findings, reason};
    use crate::Table;
    use crate::fake::{api, fake_table};
    use crate::language::{Checked, Named};
    use serde_json::{Value as Json, json};
    use std::sync::Arc;
    use sw_api_types::Effects;
    use sw_script_api::{Severity, TextPlace};
    use wire_weaver::by_path::PathOp;
    use ww_self::{ApiBundleOwned, ValueOwned};

    const NO_ARGS: PathOp = PathOp::Call(Vec::new());

    /// Every command of `api`, with the ids that lead to it.
    fn commands(api: &Arc<ApiBundleOwned>) -> Vec<(String, Vec<u32>)> {
        let mut table = Table::default();
        table.add("", &[], api);
        assert!(!table.is_cut(), "the table holds every command");
        let ids = |path: &str| table.find(path).expect("the app's own commands lie in no array").ids;
        table.iter().map(|command| (command.path.clone(), ids(&command.path))).collect()
    }

    /// What the call of `path` with `args` comes to.
    fn called(path: &str, args: &Json) -> Result<(), String> {
        let (api, table) = (api(), fake_table());
        let found = table.find(path).expect("a command");
        let params = found.command.params();
        let values = ww_json::Codec::new(&api).args_from_json(args, params).expect("the arguments fit");
        let bytes = ValueOwned::ser_args_dyn(&values, params, &api).expect("they encode");
        check(&api, &found.ids, &PathOp::Call(bytes))
    }

    #[test]
    fn of_all_commands_only_the_listed_ones_pass() {
        let api = api();
        let paths = commands(&api);
        for (path, ids) in &paths {
            let refused = check(&api, ids, &NO_ARGS).err();
            // a listed one whose arguments are looked into refuses the call for them
            let by_name = refused.as_ref().is_some_and(|why| why.ends_with(reason(path)));
            assert_eq!(!by_name, UNASKED.contains(&path.as_str()), "`{path}`: {refused:?}");
        }
        for name in UNASKED {
            assert_eq!(paths.iter().filter(|(path, _)| path == name).count(), 1, "`{name}` is a command");
        }
    }

    #[test]
    fn a_command_nobody_listed_and_an_unknown_one_are_refused() {
        let mut later = ApiBundleOwned::clone(&api());
        let view = later.root.items.iter_mut().find(|item| item.ident == "view").expect("the view");
        view.ident = "later".to_owned();
        let later = Arc::new(later);
        let new: Vec<_> = commands(&later).into_iter().filter(|(path, _)| path.starts_with("later.")).collect();
        assert!(!new.is_empty(), "there are new commands");
        for (path, ids) in new {
            let why = check(&later, &ids, &NO_ARGS).expect_err("it is not listed");
            assert!(why.contains(&path), "the refusal names `{path}`: {why}");
        }
        assert!(check(&later, &[u32::MAX], &NO_ARGS).is_err(), "an id the model does not know");
        assert!(check(&later, &[], &NO_ARGS).is_err(), "no id at all");
    }

    #[test]
    fn a_listed_command_is_called_and_nothing_else() {
        let (api, table) = (api(), fake_table());
        let ids = table.find("view.get").expect("a command").ids;
        assert_eq!(check(&api, &ids, &NO_ARGS), Ok(()));
        for op in [PathOp::Read, PathOp::Write(Vec::new()), PathOp::Open(Vec::new())] {
            assert!(check(&api, &ids, &op).is_err());
        }
    }

    #[test]
    fn no_listed_command_takes_a_path_or_keeps_or_sends_anything() {
        let table = fake_table();
        for name in UNASKED {
            let command = table.command(name).expect("a command");
            assert!(!command.args().contains(&"path"), "`{name}` takes a path");
            for effect in [Effects::PERSIST, Effects::OUTBOUND, Effects::PERMANENT, Effects::RESET] {
                assert!(!command.effects.contains(effect), "`{name}` has the effect {effect:?}");
            }
        }
    }

    #[test]
    fn only_widgets_that_draw_tracks_open() {
        for kind in ["timeline", "xy-view", "chart"] {
            assert_eq!(called("layouts.open_widget", &json!({ "kind": kind })), Ok(()), "{kind}");
        }
        for kind in ["terminal", "agent", "script", "portwright-power", "device-log", "Timeline", ""] {
            let why = called("layouts.open_widget", &json!({ "kind": kind })).expect_err(kind);
            assert!(why.contains("only a timeline"), "{why}");
        }
    }

    #[test]
    fn tiles_stay_inside_the_page() {
        assert_eq!(called("layouts.tiles.arrange", &json!({ "steps": ["PutBack", { "Front": 1 }] })), Ok(()));
        let why = called("layouts.tiles.arrange", &json!({ "steps": [{ "Front": 1 }, { "PopOut": 1 }] })).expect_err("a window of its own");
        assert!(why.contains("inside the start page"), "{why}");
    }

    #[test]
    fn arguments_that_cannot_be_read_are_refused() {
        let (api, table) = (api(), fake_table());
        for name in ["layouts.open_widget", "session.analyses.start", "layouts.tiles.arrange"] {
            let ids = table.find(name).expect("a command").ids;
            let why = check(&api, &ids, &PathOp::Call(vec![0xFF; 3])).expect_err(name);
            assert!(why.contains(name), "{why}");
        }
    }

    #[test]
    fn the_author_reads_why_before_the_run() {
        let at = |line| TextPlace { line, column: 1 };
        let call = |line, path: Option<&str>| Named {
            at: at(line),
            path: path.map(str::to_owned),
            effects: Effects::default(),
        };
        let checked = Checked {
            calls: vec![
                call(1, Some("view.show")),
                call(2, Some("pw0.vbus.on")),
                call(3, Some("session.open")),
                call(4, Some("scripts.run")),
                call(5, None),
            ],
            ..Checked::default()
        };
        let found = findings(&checked, &fake_table());
        let lines: Vec<_> = found.iter().map(|noted| (noted.at, noted.severity)).collect();
        assert_eq!(
            lines,
            [
                (Some(at(2)), Severity::Error),
                (Some(at(3)), Severity::Error),
                (Some(at(4)), Severity::Error),
                (Some(at(5)), Severity::Warning)
            ]
        );
        assert_eq!(found[0].message, "`pw0.vbus.on` is refused on a start page: it reaches a device");
        assert!(found[1].message.ends_with("it reaches another project"));
        assert!(found[2].message.ends_with("it reaches other scripts"));
        assert_eq!(found[3].message, NOT_NAMED);
    }

    #[test]
    fn the_areas_are_those_of_the_app() {
        let api = api();
        let mut areas: Vec<_> = api.root.items.iter().map(|item| item.ident.as_str()).filter(|area| *area != "devices").collect();
        areas.sort_unstable();
        assert_eq!(areas, APP_AREAS);
    }
}

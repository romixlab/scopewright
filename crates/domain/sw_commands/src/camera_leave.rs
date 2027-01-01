//! Who may open a camera of this PC: the one place that decides it (CAM-4).
//!
//! A camera sees people, so nothing but a click of a person on Preview, Record or the question for its sizes opens one. Anybody
//! else, an agent, a script or an agent on another PC, asks the person each time: no rule, no grant and no earlier yes covers
//! it. The gate asks by [asks] and leaves the cameras it was asked about ([mark]) with what let the call run. The command
//! takes that out again with [let_open], which alone makes a [Leave]; `sw_camera_in` opens no camera without one. So a command
//! that is not in [OPENS] opens none, whatever it is given.

use crate::gate::{Args, BindingKey, Leave as Bound};
use crate::process::Process;
use serde_json::Value;
use sw_api_types::SourceRefOwned;
use sw_camera_api::is_camera;
use sw_camera_in::Leave;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The command that asks a camera for its sizes.
pub(crate) const OFFERS: &str = "camera.ask_offers";
/// The command that previews a camera.
pub(crate) const PREVIEW: &str = "camera.preview";
/// The command that records sources.
pub(crate) const RECORD: &str = "capture.record";

/// The commands that may open a camera.
const OPENS: [&str; 3] = [OFFERS, PREVIEW, RECORD];

/// The commands for the level of an input. A camera has none and they open none; asked for one they ask the person all the same,
/// so that no reading of an input is ever a way to a camera.
const LEVELS: [&str; 2] = ["session.inputs.reading", "session.inputs.readings"];

/// Why a call opens no camera.
const NOT_ASKED: &str = "a person must allow each opening of a camera, and nobody allowed this one";

/// What the question says of an agent.
const SENT_ON: &str = "An agent on a cloud model sends what it sees to the maker of that model";

/// The roles of the cameras that a call at `path` with `args` names. Arguments that are not known whole may name any, which the
/// empty name stands for.
fn named(path: &str, args: &Args<'_>) -> Vec<String> {
    if !OPENS.contains(&path) && !LEVELS.contains(&path) {
        return Vec::new();
    }
    let Some(args) = args.full().and_then(|args| serde_json::from_str::<Value>(&args).ok()) else {
        return vec![String::new()];
    };
    let one = args.get("source").into_iter();
    let spec = args.get("spec").and_then(|spec| spec.get("sources"));
    let many = args.get("sources").or(spec).and_then(Value::as_array).into_iter().flatten();
    one.chain(many).filter_map(role_of).collect()
}

/// The role of `source` where it is a camera.
fn role_of(source: &Value) -> Option<String> {
    let part = |name: &str| source.get(name).and_then(Value::as_str);
    let (Some(role), Some(path)) = (part("role"), part("path")) else {
        // a source that cannot be told may be one
        return Some(String::new());
    };
    is_camera(role, path).then(|| role.to_owned())
}

/// Whether the call at `path` with `args` is about opening a camera, so that everybody but a person asks each time.
pub(crate) fn asks(path: &str, args: &Args<'_>) -> bool {
    !named(path, args).is_empty()
}

/// What tells the leave of a call that opens the cameras of `roles` from that of any other.
fn marked(mut roles: Vec<String>) -> String {
    roles.sort_unstable();
    roles.dedup();
    format!("cameras {}", roles.join(" "))
}

/// What the gate leaves for the call at `path` with `args`, where it opens cameras: those it was asked about.
pub(crate) fn mark(path: &str, args: &Args<'_>) -> Option<String> {
    let roles = if OPENS.contains(&path) { named(path, args) } else { Vec::new() };
    (!roles.is_empty()).then(|| marked(roles))
}

/// What the question of the call at `path` with `args` says after the name of who asks; `None` where it opens no camera.
pub(crate) fn says(process: &Process, path: &str, args: &Args<'_>) -> Option<String> {
    let roles = named(path, args);
    if roles.is_empty() {
        return None;
    }
    // a name comes from the camera: in quotes, its own escaped
    let names: Vec<String> = roles
        .iter()
        .map(|role| process.cameras.name_of(role).map_or_else(|| role.clone(), |name| format!("{name:?}")))
        .collect();
    let which = names.join(", ");
    Some(match path {
        OFFERS => format!("wants to open the camera {which} for a moment, to read its sizes. Its light may come on; no picture is taken"),
        PREVIEW => format!("wants to open the camera {which} and show its picture in the Record panel. {SENT_ON}"),
        RECORD => format!("wants to open the camera {which} and record it until a stop. {SENT_ON}"),
        _ => format!("wants the level of the camera {which}, which has none: nothing is opened"),
    })
}

/// The leave to open each of `cameras` for the call of `cx` at `path`: a person has it, and everybody else once a person
/// said yes to this very call.
///
/// # Errors
///
/// Nobody said yes to it, or to other cameras.
pub(crate) fn let_open(process: &Process, cx: &CallContext, (path, cameras): (&str, &[SourceRefOwned])) -> Result<Vec<Leave>, Error> {
    let mark = marked(cameras.iter().map(|camera| camera.role.0.to_string()).collect());
    // taken out for a person too, so that nothing stays behind
    let left = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, mark.as_bytes());
    let is_allowed = matches!(left, Bound::Given(binding) if binding.is_a_persons() && binding.approver.is_some());
    if !is_allowed && !process.is_person(connection(cx)) {
        return Err(Error::denied(NOT_ASKED.to_owned()));
    }
    Ok(cameras.iter().map(|_| Leave::of_a_person()).collect())
}

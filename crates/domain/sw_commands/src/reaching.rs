//! The commands that reach past the caller's own project, which ask the person whatever the policy allows, and the
//! projects a caller sees.

use crate::calls::connection;
use crate::process::Process;
use std::sync::atomic::Ordering;
use sw_api_types::SessionId;
use wire_weaver::CallContext;

/// The commands that open a project or show those of others: an agent on another PC asks first (AI-32).
const OPENING: [&str; 2] = ["session.open", "session.compare"];

/// The commands that close the caller's project: they end a recording that runs in it.
const CLOSING: [&str; 2] = ["session.project.close", "session.project.discard_and_close"];

/// The commands that take a device from the role in their arguments, or open it anew.
const TAKING: [&str; 5] = ["hub.bind", "hub.connect", "hub.disconnect", "hub.move_to", "hub.remove"];

/// The command that gives the devices the roles of a layout, whichever those are, and arranges every window.
const SEATING: &str = "layouts.load";

/// The command that sets how every project records a sound card.
const SOUND: &str = "session.sources.lay_out";

/// Whether the call at `path` of the caller of `cx`, with the arguments `args`, asks the person even where the policy
/// allows it: `None` for arguments that are not known whole.
pub(crate) fn asks(process: &Process, cx: &CallContext, (path, args): (&str, Option<&str>)) -> bool {
    match path {
        _ if OPENING.contains(&path) => process.actors.is_far(connection(cx)),
        _ if CLOSING.contains(&path) => process.session(cx).recording().load(Ordering::Acquire),
        _ if TAKING.contains(&path) => cuts(process, cx, args),
        SEATING => process.seated_in(connection(cx)).is_some() || !recorded_elsewhere(process, cx).is_empty(),
        SOUND => process.seated_in(connection(cx)).is_some(),
        _ => false,
    }
}

/// The roles of the devices that projects other than the caller's record.
fn recorded_elsewhere(process: &Process, cx: &CallContext) -> Vec<String> {
    let own = process.session(cx).id;
    let sessions = process.sessions().into_iter();
    let others = sessions.filter(|session| session.id != own && session.recording().load(Ordering::Acquire));
    others
        .flat_map(|session| crate::record::recorded(&session))
        .map(|source| source.role.0.into_inner())
        .collect()
}

/// Whether a call of [TAKING] with `args` reaches a device that another project records: the one under its role, or the
/// one it names, which leaves the role it has. Arguments that cannot be told reach any.
fn cuts(process: &Process, cx: &CallContext, args: Option<&str>) -> bool {
    let recorded = recorded_elsewhere(process, cx);
    if recorded.is_empty() {
        return false;
    }
    let Some(args) = args.and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok()) else {
        return true;
    };
    let named = |name: &str| args.get(name).and_then(serde_json::Value::as_str);
    let Some(role) = named("role") else { return true };
    let leaves = named("device").and_then(|key| crate::hub::role_of(process, key));
    recorded.iter().any(|recorded| recorded == role || Some(recorded) == leaves.as_ref())
}

/// The one project the caller of `cx` sees, for an agent on another PC and its scripts; `None` for a caller who sees all.
pub(crate) fn only(process: &Process, cx: &CallContext) -> Option<SessionId> {
    let connection = connection(cx);
    process.actors.is_far(connection).then(|| process.session(cx).id)
}

/// Whether the caller of `cx` sees that project `id` is open.
pub(crate) fn sees(process: &Process, cx: &CallContext, id: SessionId) -> bool {
    only(process, cx).is_none_or(|own| own == id)
}

//! The commands that reach past the caller's own project, which ask the person whatever the policy allows, and the
//! projects a caller sees.

use crate::gate::{BindingKey, Leave};
use crate::held::SESSION_MOVED;
use crate::process::Process;
use crate::state::Session;
use crate::tiling;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::SessionId;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::{Error, ErrorKind};

/// The commands that end or delete the work of any project: a restart of the app ends every recording, and a recovered
/// project may be anyone's.
const LOSING: [&str; 2] = ["session.discard_untitled", "updates.restart"];

/// The commands that open a project or show those of others: an agent on another PC asks first (AI-32).
const OPENING: [&str; 2] = ["session.open", "session.compare"];

/// The command that closes a project with nothing unsaved: it ends a recording that runs there.
pub(crate) const CLOSING: &str = "session.project.close";

/// The commands that delete what the project the caller is on holds. An agent in no tile may be on any project.
const ERASING: [&str; 2] = [DISCARDING, REMOVING];

/// The command that closes a project with what is unsaved in it.
pub(crate) const DISCARDING: &str = "session.project.discard_and_close";

/// The command that deletes a tape.
pub(crate) const REMOVING: &str = "session.tapes.remove";

/// The commands that take a device from the role in their arguments, or open it anew.
const TAKING: [&str; 5] = ["hub.bind", "hub.connect", "hub.disconnect", "hub.move_to", "hub.remove"];

/// The command that ends the wait of a recording whose device is unplugged, in whichever project it records (REC-19).
const WAITING: &str = "session.inputs.when_back";

/// The command that gives the devices the roles of a layout, whichever those are, and arranges every window.
const SEATING: &str = "layouts.load";

/// The command that writes an export.
pub(crate) const EXPORTING: &str = "session.exports.start";

/// The commands that set how every project records an input.
const INPUTS: [&str; 3] = ["session.sources.lay_out", "session.inputs.set_format", WAITING];

/// Whether the call at `path` of the caller of `cx`, with the arguments `args`, asks the person even where the policy
/// allows it: `None` for arguments that are not known whole. A call that moves tiles is ruled by [tiling::asks].
pub(crate) fn asks(process: &Process, cx: &CallContext, (path, args): (&str, Option<&str>)) -> bool {
    match path {
        _ if LOSING.contains(&path) => true,
        _ if OPENING.contains(&path) => process.actors.is_far(connection(cx)),
        CLOSING => process.session(cx).recording().load(Ordering::Acquire),
        _ if ERASING.contains(&path) => {
            let session = process.session(cx);
            !session.is_own_of(process.actors.arrival(connection(cx))) || session.recording().load(Ordering::Acquire)
        }
        _ if TAKING.contains(&path) => cuts(process, cx, args),
        SEATING => process.seated_in(connection(cx)).is_some() || !recorded_elsewhere(process, cx).is_empty(),
        _ if INPUTS.contains(&path) => sets_for_all(process, cx, (path, args)),
        _ => false,
    }
}

/// Whether the call at `path`, one of [INPUTS], with the arguments `args` reaches past the caller's own project: an agent
/// in a tile sets an input for every project, and an end of a wait ends the recording that waits.
fn sets_for_all(process: &Process, cx: &CallContext, (path, args): (&str, Option<&str>)) -> bool {
    process.seated_in(connection(cx)).is_some() || (path == WAITING && cuts(process, cx, args))
}

/// Whether [asks] decides on the call at `path` by what is so as it asks: the command checks that again as it runs.
pub(crate) fn is_checked(path: &str) -> bool {
    path == CLOSING || ERASING.contains(&path) || tiling::is_checked(path)
}

/// The whole paths of the files that the call at `path` with `args` writes and that agents follow as instructions, for a
/// caller who is no person: such a call asks each time. Only an export has them: every other command writes files of an
/// extension that none of them has. `args` that are not known whole tell none, and the command then refuses them itself.
pub(crate) fn instructions(process: &Arc<Process>, cx: &CallContext, (path, args): (&str, Option<&str>)) -> Vec<String> {
    let args = args.filter(|_| path == EXPORTING);
    args.map(|args| crate::session::instructions(process, cx, args)).unwrap_or_default()
}

/// Whether the caller of `cx` may export over the instruction files `files`: a person approved this call with them shown.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn allowed(process: &Process, cx: &CallContext, files: &[String]) -> bool {
    files.is_empty() || locked(&process.bindings).take_allowed(&BindingKey::of(cx, Access::Call, EXPORTING), files)
}

/// The session of the caller of `cx`, for its call at `path`, one that [is_checked]; a call past no gate has it unasked.
///
/// # Errors
///
/// The gate let the call run in another session than its caller is on now.
pub(crate) fn checked(process: &Process, cx: &CallContext, path: &str) -> Result<Arc<Session>, Error> {
    let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    let session = process.session(cx);
    match leave {
        Leave::Given(binding) | Leave::Other(binding) if binding.session != session.id => {
            Err(Error::new(ErrorKind::Denied, SESSION_MOVED.to_owned()))
        }
        Leave::Given(_) | Leave::Other(_) | Leave::Unasked => Ok(session),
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

/// Whether a call of [TAKING] or [WAITING] with `args` reaches a device that another project records: the one under its
/// role or its source's, or the one it names, which leaves the role it has. Arguments that cannot be told reach any.
fn cuts(process: &Process, cx: &CallContext, args: Option<&str>) -> bool {
    let recorded = recorded_elsewhere(process, cx);
    if recorded.is_empty() {
        return false;
    }
    let Some(args) = args.and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok()) else {
        return true;
    };
    let named = |name: &str| args.get(name).and_then(serde_json::Value::as_str);
    let of_source = || args.get("source")?.get("role")?.as_str();
    let Some(role) = named("role").or_else(of_source) else {
        return true;
    };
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

#[cfg(test)]
mod tests {
    use super::{ERASING, LOSING};
    use std::collections::BTreeSet;
    use sw_actors::counted;
    use sw_api_types::Effects;
    use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};

    /// The destructive commands a grant may cover, each with why it need not ask each time.
    const GRANTED: [(&str, &str); 6] = [
        (
            "devices",
            "holds the devices: a call of one is ruled by its own effects, and a grant names the device",
        ),
        ("layouts.delete", "deletes one saved layout, which holds no recorded data"),
        ("layouts.replace", "replaces one saved layout, which holds no recorded data"),
        (
            "session.project.discard_and_close",
            "of ERASING: goes unasked only in the caller's own project, while that does not record",
        ),
        (
            "session.tapes.remove",
            "of ERASING: goes unasked only in the caller's own project, while that does not record",
        ),
        ("session.tapes.remove_file_run", "removes a run read from a file, which stays"),
    ];

    /// The paths below `level` that count as destructive for an agent.
    fn destructive(level: &ApiLevelOwned, prefix: &str, api: &ApiBundleOwned, found: &mut BTreeSet<String>) {
        for item in &level.items {
            let path = format!("{prefix}{}", item.ident);
            if matches!(item.kind, ApiItemKindOwned::Trait { .. }) {
                let below = item.get_as_level(api).expect("an area's level is in the bundle");
                destructive(below, &format!("{path}."), api, found);
            } else if counted(item.effects()).contains(Effects::DESTRUCTIVE) {
                found.insert(path);
            }
        }
    }

    #[test]
    fn every_destructive_command_asks_each_time_or_says_why_not() {
        let (api, mut found) = (crate::api(), BTreeSet::new());
        destructive(&api.root, "", &api, &mut found);
        let granted = GRANTED.map(|(path, _)| path);
        let named: BTreeSet<String> = LOSING.iter().chain(&granted).map(|path| (*path).to_owned()).collect();
        assert_eq!(found, named, "a destructive command goes into LOSING, or into GRANTED with its reason");
        assert_eq!(named.len(), LOSING.len() + GRANTED.len(), "none is in both");
        for (path, _) in GRANTED.iter().filter(|(_, why)| why.starts_with("of ERASING")) {
            assert!(ERASING.contains(path), "{path} asks in a project of others");
        }
    }
}

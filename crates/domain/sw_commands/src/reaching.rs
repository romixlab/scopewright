//! The commands that reach past the project of the call, or lose what it holds: they ask the person whatever the policy allows.

use crate::data_asks;
use crate::gate::{Args, BindingKey, Leave as Bound};
use crate::process::Process;
use crate::state::Session;
use crate::tiling;
use crate::working::{PROJECT_CLOSED, denied};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::Effects;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The commands that end or delete the work of any project: a restart of the app ends every recording, and a recovered
/// project may be anyone's.
const LOSING: [&str; 2] = ["session.discard_untitled", "updates.restart"];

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

/// The command that ends the wait of a recording whose device is unplugged, in whichever project it records (REC-19); it
/// asks each time where that is another one than the caller's, else as the other settings of an input do.
const WAITING: &str = "session.inputs.when_back";

/// The command that gives the devices the roles of a layout, whichever those are, and arranges every window.
const SEATING: &str = "layouts.load";

/// The command that writes an export.
pub(crate) const EXPORTING: &str = "session.exports.start";

/// The commands that change what every project shares: how an input is recorded and shown, a device's name and pin. They
/// ask only while another project records.
const SHARED: [&str; 5] = [
    "session.sources.lay_out",
    "session.inputs.set_format",
    "session.inputs.set_mode",
    "hub.label",
    "hub.pin",
];

/// The commands the built-in policy asks nothing about, each with the one effect that is left out of its question. They add
/// a file of the app that replaces none, show a folder, ask for the newest release as the app does by itself, or measure an
/// input, which a recording opens unasked too.
const HARMLESS: [(&str, Effects); 7] = [
    ("layouts.save", Effects::PERSIST),
    ("picture.save", Effects::PERSIST),
    ("session.project.spill", Effects::PERSIST),
    ("session.compare", Effects::PERSIST),
    ("session.open_projects_folder", Effects::ACTUATE),
    ("session.inputs.reading", Effects::ACTUATE),
    ("updates.check", Effects::OUTBOUND),
];

/// The command that follows the levels of inputs, as harmless as [HARMLESS] unless it takes one from another program.
const FOLLOWING: &str = "session.inputs.readings";

/// The commands that save the caller's project, as harmless as [HARMLESS] where that project is the caller's own.
const SAVING: [&str; 2] = ["session.project.save", "session.project.save_as"];

/// The command that puts a file into the project, part by part.
const PUTTING: &str = "data.put_file";

/// Whether a call asks the person even where the policy allows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    /// The policy alone decides.
    No,
    /// Each time.
    EachTime,
    /// Until its caller has the leave a yes gives, for as long as its program runs.
    Once,
}

/// Whether the call at `path` of the caller of `cx`, with the arguments `args`, asks the person even where the policy
/// allows it. A call that moves tiles is ruled by [tiling::asks].
pub(crate) fn asks(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Asks {
    if each_time(process, cx, (path, args)) {
        return Asks::EachTime;
    }
    if process.is_person(connection(cx)) {
        return Asks::No;
    }
    // A layout asks each time while another project records, so it is none of these.
    let reaches = (SHARED.contains(&path) || path == WAITING) && !recorded_elsewhere(process, cx).is_empty();
    if reaches && !locked(&process.works).may_share(connection(cx)) {
        Asks::Once
    } else {
        Asks::No
    }
}

/// The effect that the built-in policy does not ask about for the call at `path` of the caller of `cx`, with the arguments
/// `args`; `None` where it asks as ever: a new file too once the disk has less left than the setting `data.keep_free`. A
/// rule that a person wrote still asks or refuses.
pub(crate) fn harmless(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Option<Effects> {
    if process.is_person(connection(cx)) {
        return None;
    }
    let is_own = || process.session(cx).is_ok_and(|session| session.is_own_of(process.actors.arrival(connection(cx))));
    if path == FOLLOWING {
        let takes_over = told(args).and_then(|args| args.get("take_over")?.as_bool());
        return (takes_over == Some(false)).then_some(Effects::ACTUATE);
    }
    if SAVING.contains(&path) {
        return (is_own() && has_room(process, cx)).then_some(Effects::PERSIST);
    }
    let effect = HARMLESS.iter().find(|(name, _)| *name == path).map(|(_, effect)| *effect)?;
    (effect != Effects::PERSIST || has_room(process, cx)).then_some(effect)
}

/// Whether the disk of the caller's project has the space left that the setting `data.keep_free` keeps. One that does not
/// tell has it, and so has a session without one.
#[cfg(not(target_arch = "wasm32"))]
fn has_room(process: &Process, cx: &CallContext) -> bool {
    process.session(cx).is_ok_and(|session| {
        let keep = locked(&process.settings).settings_of(session.id).data.keep_free;
        crate::disk::beside(&session).is_none_or(|free| free.get() >= keep.get())
    })
}

/// A page of the web asks no disk.
#[cfg(target_arch = "wasm32")]
const fn has_room(_process: &Process, _cx: &CallContext) -> bool {
    true
}

/// `args` as a value; `None` where they are not known whole.
fn told(args: &Args<'_>) -> Option<serde_json::Value> {
    serde_json::from_str(args.whole()?).ok()
}

/// Whether the call at `path` with `args` loses or ends work of others, so it asks each time.
fn each_time(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> bool {
    match path {
        _ if LOSING.contains(&path) => true,
        CLOSING => process.session(cx).is_ok_and(|session| session.recording().load(Ordering::Acquire)),
        _ if ERASING.contains(&path) => {
            let is_quiet = |session: Arc<Session>| {
                session.is_own_of(process.actors.arrival(connection(cx))) && !session.recording().load(Ordering::Acquire)
            };
            !process.session(cx).is_ok_and(is_quiet)
        }
        WAITING => cuts(process, cx, args),
        PUTTING => is_large(process, cx, args),
        _ if TAKING.contains(&path) => cuts(process, cx, args),
        SEATING => !recorded_elsewhere(process, cx).is_empty(),
        _ => false,
    }
}

/// Whether the part of a file in `args` is the one with which it passes the setting data.ask_above: a file is asked
/// for once. A person's own window asks them before it sends one.
fn is_large(process: &Process, cx: &CallContext, args: &Args<'_>) -> bool {
    let Ok(session) = process.session(cx) else { return false };
    let ask_above = locked(&process.settings).settings_of(session.id).data.ask_above.get();
    let args = args.whole().and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
    let Some(part) = args.as_ref().and_then(|args| args.get("part")) else {
        return true;
    };
    let at = part.get("at").and_then(|at| ww_si::exact_units::serde::with_unit::deserialize(at).ok());
    let Some(at) = at.map(ww_si::Bytes::<u64>::get) else { return true };
    let content = part.get("content");
    let bytes = content.and_then(|content| content.get("Bytes")?.as_array().map(Vec::len));
    let text = content.and_then(|content| content.get("Text")?.as_str().map(str::len));
    let len = bytes.or(text).unwrap_or(0) as u64;
    at <= ask_above && ask_above < at.saturating_add(len)
}

/// Whether [asks] decides on the call at `path` by what is so as it asks: the command checks that again as it runs.
pub(crate) fn is_checked(path: &str) -> bool {
    path == CLOSING || ERASING.contains(&path) || tiling::is_checked(path)
}

/// The whole paths of the files that the call at `path` with `args` writes and that agents follow as instructions, for a
/// caller who is no person: such a call asks each time. Only an export and data taken out have them: every other command writes files of an
/// extension that none of them has. `args` that are not known whole tell none, and the command then refuses them itself.
pub(crate) fn instructions(process: &Arc<Process>, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> Vec<String> {
    if path == data_asks::TAKING_OUT {
        return data_asks::instructions(process, cx, args);
    }
    let args = (path == EXPORTING).then(|| args.whole()).flatten();
    args.map(|args| crate::session::instructions(process, cx, args)).unwrap_or_default()
}

/// The session of the caller of `cx`, for its call at `path`, one that [is_checked]; a call past no gate has it unasked.
///
/// # Errors
///
/// The project the gate let the call run in closed, or it let another one run.
pub(crate) fn checked(process: &Process, cx: &CallContext, path: &str) -> Result<Arc<Session>, Error> {
    let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    let session = process.session(cx)?;
    match leave {
        Bound::Given(binding) | Bound::Other(binding) if binding.project != Some(session.key()) => Err(denied(PROJECT_CLOSED)),
        Bound::Given(_) | Bound::Other(_) | Bound::Unasked => Ok(session),
    }
}

/// The roles of the devices that projects other than the caller's record.
fn recorded_elsewhere(process: &Process, cx: &CallContext) -> Vec<String> {
    let own = process.session(cx).ok().map(|session| session.id);
    let sessions = process.sessions().into_iter();
    let others = sessions.filter(|session| Some(session.id) != own && session.recording().load(Ordering::Acquire));
    others
        .flat_map(|session| crate::record::recorded(&session))
        .map(|source| source.role.0.into_inner())
        .collect()
}

/// Whether a call of [TAKING] or [WAITING] with `args` reaches a device that another project records: the one under its
/// role or its source's, or the one it names, which leaves the role it has. Arguments that cannot be told reach any.
fn cuts(process: &Process, cx: &CallContext, args: &Args<'_>) -> bool {
    let recorded = recorded_elsewhere(process, cx);
    if recorded.is_empty() {
        return false;
    }
    let Some(args) = told(args) else {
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

//! The gate: every call through [Served](crate::Served) asks the actors first, and a device call that acts on
//! hardware leaves what let it run for the act its device writes.

use crate::held;
use crate::marks;
use crate::process::Process;
use crate::reaching;
use crate::read_only;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_actors::{Call, Connection, Device, Rights, Ruling, clipped, counted};
use sw_api_types::{
    APPROVAL_ARGS_MAX, ARGS_TEXT_MAX, ActViewOwned, ActorId, ActorInfoOwned, ActorKind, Authority, Effects, OutcomeOwned, PATH_MAX,
    RoleOwned, SessionId, SessionTime, TimeRange,
};
use sw_script_api::ScriptRunId;
use wire_weaver::CallContext;
use wire_weaver::authorize::{Access, Authorize, Denied, Mounted, Pending, Resource, Verdict};
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned};
use ww_si::Bytes;

/// Most rulings kept for device calls on their way to the device; one more drops the oldest, whose act is then
/// written without them.
pub const BINDINGS_MAX: usize = 256;

/// The effects that make a device call an act on the Who track.
const ACTING: Effects = Effects::ACTUATE
    .union(Effects::RESET)
    .union(Effects::DESTRUCTIVE)
    .union(Effects::PERMANENT)
    .union(Effects::PERSIST)
    .union(Effects::OUTBOUND);

/// The calls of `actors` that give rights: only a person may make them, whatever the policy says.
const GIVES: [&str; 4] = ["set_policy", "grant", "answer", "resume"];

/// The calls of `actors` that only take rights away: any actor may make them, whatever the policy says.
const TAKES_AWAY: [&str; 2] = ["stop", "revoke"];

/// The commands that end or hold a run of a script. For anyone but a person they count as acting on a device when a
/// person started the run: what it holds on or does to a device changes with it.
const ON_A_RUN: [&str; 2] = ["scripts.stop", "scripts.pause"];

/// Decides each call of the command API with the actors.
pub struct Gate {
    process: Arc<Process>,
}

impl Gate {
    pub(crate) fn new(process: Arc<Process>) -> Self {
        Self { process }
    }
}

impl Authorize for Gate {
    fn check(&self, cx: &CallContext, resource: &Resource<'_>) -> Verdict {
        let asked = Asked::of(&self.process, cx, resource);
        let mut check = marks::gate_check(asked.path());
        if asked.changes_read_only(&self.process, cx) {
            return Verdict::Deny(Denied::because(read_only::REFUSED.to_owned()));
        }
        let call = Call {
            connection: Connection(cx.connection.0),
            device: asked
                .role
                .as_deref()
                .map_or(Device::App, |name| Device::Role { name, key: asked.device.as_deref() }),
            path: &asked.path,
            args: &asked.args.text,
            args_hidden: asked.args.hidden,
            session: asked.session,
            project: &asked.project,
            effects: asked.declared,
            rights: asked.rights,
        };
        let ruling = self.process.actors.rule(&call, asked.start);
        marks::ruled(&mut check, &ruling);
        match ruling {
            Ruling::Allow { actor, via } => {
                asked.bind(&self.process, actor, None, via);
                Verdict::Allow
            }
            Ruling::Refuse { actor, why } => {
                if let Some(actor) = actor {
                    asked.ended(&self.process, actor, OutcomeOwned::Denied);
                }
                Verdict::Deny(Denied::because(why.to_string()))
            }
            Ruling::Held { actor, approval, expires, waiter } => {
                let held = held::Held { actor, approval, expires, waiter };
                Verdict::Pending(Pending::new(held::wait(self.process.clone(), asked, held)))
            }
        }
    }
}

/// A call as the gate asked the actors about it.
pub(crate) struct Asked {
    /// The role of the device it reaches, `None` for an app command.
    role: Option<String>,
    /// The hub's key of that device; `None` for one not from the hub.
    device: Option<String>,
    path: String,
    args: Args,
    /// The session the caller was on when it asked, and the name of its project.
    session: SessionId,
    project: String,
    /// What the call declares; the actors count it by who calls.
    declared: Effects,
    /// What the call counts as for an agent.
    effects: Effects,
    rights: Rights,
    /// A device call that acts on hardware: it gets an act.
    acting: bool,
    key: BindingKey,
    /// The bytes a device call carries, which its device must get.
    payload: Vec<u8>,
    /// A device call that leaves what let it run, for the device to compare.
    bound: bool,
    pub(crate) start: SessionTime,
}

impl Asked {
    fn of(process: &Process, cx: &CallContext, resource: &Resource<'_>) -> Self {
        let (role, device) = resource.mount.and_then(device_index).and_then(|at| seat(process, at)).unzip();
        let session = process.session(cx);
        let path = path_of(resource, role.as_deref());
        let args = Args::of(resource);
        let is_on_a_run = role.is_none() && ON_A_RUN.contains(&path.as_str());
        let mut declared = declared(resource);
        if is_on_a_run && is_of_a_person(process, cx, &args) {
            declared = declared.union(Effects::ACTUATE);
        }
        let effects = counted(declared);
        // An item of a sink is part of the sink's open, which has the act.
        let acting = role.is_some() && effects.bits() & ACTING.bits() != 0 && !sink_item(resource);
        let whole = (args.hidden == Bytes::new(0)).then_some(args.text.as_str());
        let asks = reaching::asks(process, cx, (&path, whole));
        Asked {
            session: session.id,
            project: session.info().name.as_str().to_owned(),
            device: device.flatten(),
            rights: if asks { Rights::Asks } else { rights(resource) },
            args,
            acting,
            key: BindingKey::of(cx, resource.access, &path),
            payload: payload(resource, role.is_some()),
            bound: role.is_some() && declared != Effects::READ && !sink_item(resource),
            role,
            path,
            declared,
            effects,
            start: process.clock.now(),
        }
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// Whether the caller is still on the session it asked for.
    pub(crate) fn stays(&self, process: &Process) -> bool {
        process.session_of(Connection(self.key.connection)).id == self.session
    }

    /// Whether the call would change the caller's session while it follows a project another process writes.
    fn changes_read_only(&self, process: &Process, cx: &CallContext) -> bool {
        let read = self.effects == Effects::READ;
        read_only::refuses(&self.path, read, self.acting) && process.session(cx).read_only()
    }

    /// Leaves what let the call run for the device's act.
    pub(crate) fn bind(self, process: &Process, actor: ActorId, approver: Option<ActorId>, via: Authority) {
        if !self.bound {
            return;
        }
        let binding = Binding {
            actor,
            approver,
            via,
            start: self.start,
            args: clipped(&self.args.text, ARGS_TEXT_MAX),
            effects: self.effects,
            acting: self.acting,
            device: self.device,
            payload: self.payload,
            session: self.session,
        };
        crate::lock::locked(&process.bindings).put(self.key, binding);
    }

    /// Writes the act of a call that ended before it ran: refused, timed out.
    pub(crate) fn ended(self, process: &Process, actor: ActorId, outcome: OutcomeOwned) {
        if !self.acting {
            return;
        }
        let binding = Binding {
            actor,
            approver: None,
            via: Authority::Policy,
            start: self.start,
            args: clipped(&self.args.text, ARGS_TEXT_MAX),
            effects: self.effects,
            acting: true,
            device: self.device,
            payload: self.payload,
            session: self.session,
        };
        let session = process.session_of(Connection(self.key.connection));
        session.record(binding.act(self.role.as_deref(), &self.path, process.clock.now(), outcome));
    }
}

/// What let a device call run, from the gate to the act its device writes.
#[derive(Debug, Clone)]
pub(crate) struct Binding {
    pub(crate) actor: ActorId,
    pub(crate) approver: Option<ActorId>,
    pub(crate) via: Authority,
    pub(crate) start: SessionTime,
    pub(crate) args: String,
    pub(crate) effects: Effects,
    /// The call acts on hardware: it gets an act.
    pub(crate) acting: bool,
    /// The hub's key of the device it was let run on.
    device: Option<String>,
    /// The bytes it was let carry.
    payload: Vec<u8>,
    /// The session it was asked for.
    session: SessionId,
}

impl Binding {
    /// Whether it let run the call that carries `payload` to the device of `device`.
    fn lets(&self, device: Option<&str>, payload: &[u8]) -> bool {
        self.device.as_deref() == device && self.payload == payload
    }

    /// Whether a person approved the call for another session than `session`, where its caller is now.
    pub(crate) fn left(&self, session: SessionId) -> bool {
        matches!(self.via, Authority::Approval(_)) && self.session != session
    }

    /// The act of the call at `path` on the device under `role`, ended at `end` with `outcome`.
    pub(crate) fn act(&self, role: Option<&str>, path: &str, end: SessionTime, outcome: OutcomeOwned) -> ActViewOwned {
        let span = TimeRange::new(self.start, end.max(self.start)).expect("the end is at or after the start");
        ActViewOwned {
            span,
            actor: self.actor,
            approver: self.approver,
            via: self.via,
            role: role.and_then(|role| MaxLen::new(role.to_owned()).ok()).map(RoleOwned),
            path: MaxLen::new(clipped(path, PATH_MAX)).expect("clipped to PATH_MAX"),
            args: MaxLen::new(clipped(&self.args, ARGS_TEXT_MAX)).expect("clipped to ARGS_TEXT_MAX"),
            effects: self.effects,
            outcome,
        }
    }
}

/// Which call a binding is for: the connection, the caller's trace, what it does and the path.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BindingKey {
    connection: u32,
    trace: Option<[u8; 16]>,
    access: Access,
    path: String,
}

impl BindingKey {
    pub(crate) fn of(cx: &CallContext, access: Access, path: &str) -> Self {
        let trace = cx.trace.map(|trace| trace.trace_id.0);
        Self {
            connection: cx.connection.0,
            trace,
            access,
            path: path.to_owned(),
        }
    }
}

/// The bindings of device calls the gate let through, oldest first, at most [BINDINGS_MAX].
#[derive(Debug, Default)]
pub(crate) struct Bindings {
    queue: VecDeque<(BindingKey, Binding)>,
}

impl Bindings {
    fn put(&mut self, key: BindingKey, binding: Binding) {
        if self.queue.len() >= BINDINGS_MAX {
            self.queue.pop_front();
        }
        self.queue.push_back((key, binding));
    }

    /// What let the call of `key` run, which carries `payload` to the device of `device`; taken out.
    pub(crate) fn take(&mut self, key: &BindingKey, device: Option<&str>, payload: &[u8]) -> Leave {
        let lets = |(k, binding): &(BindingKey, Binding)| k == key && binding.lets(device, payload);
        if let Some((_, binding)) = self.queue.iter().position(lets).and_then(|at| self.queue.remove(at)) {
            return Leave::Given(binding);
        }
        let other = self.queue.iter().position(|(k, _)| k == key).and_then(|at| self.queue.remove(at));
        other.map_or(Leave::Unasked, |(_, binding)| Leave::Other(binding))
    }
}

/// What the gate left for a call that reached its device.
pub(crate) enum Leave {
    /// The call may run on this device.
    Given(Binding),
    /// The gate let it run on another device, so not on this one.
    Other(Binding),
    /// The gate leaves nothing for such a call: a read, an item of an open sink.
    Unasked,
}

/// The bytes `resource` carries to its device (`device`), none for a call of the app or one that carries none.
fn payload(resource: &Resource<'_>, device: bool) -> Vec<u8> {
    let carried = resource.payload.as_ref().filter(|_| device);
    carried.and_then(|payload| payload.bytes().ok()).map(|bytes| bytes.into_owned()).unwrap_or_default()
}

/// The index of the device a request into a mount slot goes to: the root's only slots are `devices[]`, so the
/// slot's path is the id of `devices`, the index, then the id of the slot's `api`.
// spirit-level: allow(exact-units-plain-number) the index of the generated devices[] array, a plain u32 on the wire
fn device_index(mount: Mounted<'_>) -> Option<u32> {
    mount.api_path.get(1).copied()
}

/// The dotted path of a call on the device under `role`, at `path` in its API `api`: `devices.pw0.plug.vbus_cycle`;
/// item ids stand in for names the model doesn't have.
pub(crate) fn device_path(role: &str, api: Option<&ApiBundleOwned>, path: &[u32]) -> String {
    let mut text = format!("devices.{role}");
    match api.and_then(|api| api.item_chain(path)) {
        Some(chain) => {
            for (item, index) in chain {
                text.push('.');
                text.push_str(&item.ident);
                if let Some(index) = index {
                    text.push_str(&format!("[{index}]"));
                }
            }
        }
        None => path.iter().for_each(|id| text.push_str(&format!(".#{id}"))),
    }
    text
}

/// The dotted path of an app command, from its items: `actors.answer`.
fn app_path(resource: &Resource<'_>) -> String {
    let Some(items) = resource.items else {
        return String::from("?");
    };
    let names: Vec<String> = items
        .iter()
        .map(|step| match step.index {
            Some(index) => format!("{}[{index}]", step.ident),
            None => step.ident.to_owned(),
        })
        .collect();
    names.join(".")
}

/// Whether `resource` is an item written to a sink that is open: a write to a sink rather than to a property.
fn sink_item(resource: &Resource<'_>) -> bool {
    let sink = |item: &ApiItemOwned| match item.kind {
        ApiItemKindOwned::Stream { is_up, .. } => !is_up,
        ApiItemKindOwned::FlowSink { .. } => true,
        _ => false,
    };
    resource.access == Access::Write && resource.item_model().is_some_and(|(_, item)| sink(item))
}

/// What a call of `resource` declares: a read changes nothing.
fn declared(resource: &Resource<'_>) -> Effects {
    match resource.access {
        Access::Read | Access::Observe | Access::Introspect => Effects::READ,
        Access::Call | Access::Write | Access::Stream => resource.effects(),
    }
}

/// The path of `resource` as the actors know it: below its device's `role`, or an app command's.
fn path_of(resource: &Resource<'_>, role: Option<&str>) -> String {
    let (Some(mount), Some(role)) = (resource.mount, role) else {
        return app_path(resource);
    };
    let below = resource.path.and_then(|path| path.get(mount.api_path.len()..)).unwrap_or_default();
    device_path(role, mount.api, below)
}

/// Whether the caller of `cx`, who is no person, names a run in `args` that a person started. A run that cannot be read
/// counts as one; one that is not known has nothing to stop.
fn is_of_a_person(process: &Process, cx: &CallContext, args: &Args) -> bool {
    let is_person = |info: &ActorInfoOwned| info.kind == ActorKind::Person;
    if process.actors.me(Connection(cx.connection.0)).is_ok_and(|caller| is_person(&caller)) {
        return false;
    }
    let named: Option<Value> = serde_json::from_str(&args.text).ok();
    let run = named.and_then(|args| args.get("run")?.as_u64()).and_then(|run| u32::try_from(run).ok());
    let Some(run) = run else { return true };
    let of = process.scripts.runs.of(ScriptRunId(run));
    // who started it and is not known any more counts as a person
    of.is_some_and(|of| process.actors.get(of.started_by).is_none_or(|starter| is_person(&starter)))
}

/// The role of the device at `at`, and the hub's key of the device it has or, while it is unplugged, had last.
fn seat(process: &Process, at: u32) -> Option<(String, Option<String>)> {
    let (role, mounted) = process.devices.seat_of(at)?;
    let key = mounted.unwrap_or_else(|| process.actors.device_of(&role));
    Some((role, key))
}

/// A call's arguments as JSON text for the approval.
struct Args {
    /// The text, or why there is none.
    text: String,
    /// How much of them `text` does not show; not 0 for arguments that cannot be read.
    hidden: Bytes<u32>,
}

impl Args {
    fn of(resource: &Resource<'_>) -> Self {
        match resource.payload_text(APPROVAL_ARGS_MAX) {
            Ok(Some(shown)) if shown.cut => {
                // Only the whole text tells its length.
                let whole = resource.payload_text(usize::MAX).ok().flatten();
                let hidden = whole.as_ref().and_then(|whole| whole.text.as_bytes().get(shown.text.len()..));
                Self {
                    hidden: hidden.map_or(Bytes::new(u32::MAX), size),
                    text: shown.text,
                }
            }
            Ok(Some(shown)) => Self { text: shown.text, hidden: Bytes::new(0) },
            Ok(None) => Self { text: String::new(), hidden: Bytes::new(0) },
            Err(e) => {
                let carried = resource.payload.as_ref().and_then(|payload| payload.bytes().ok());
                Self {
                    text: format!("(arguments not readable: {e})"),
                    hidden: carried.map_or(Bytes::new(1), |bytes| size(&bytes).max(Bytes::new(1))),
                }
            }
        }
    }
}

/// How long `bytes` are, or the most that fits.
fn size(bytes: &[u8]) -> Bytes<u32> {
    Bytes::new(u32::try_from(bytes.len()).unwrap_or(u32::MAX))
}

/// How the call touches the actors' rights: the `actors` commands that give or take them pass hard rules, not the
/// policy.
fn rights(resource: &Resource<'_>) -> Rights {
    let Some(items) = resource.items else {
        return Rights::Policy;
    };
    let area = items.first().map(|step| step.ident);
    let item = items.last().map(|step| step.ident);
    match (area, item) {
        (Some("actors"), Some(item)) if items.len() == 2 && GIVES.contains(&item) => Rights::Gives,
        (Some("actors"), Some(item)) if items.len() == 2 && TAKES_AWAY.contains(&item) => Rights::TakesAway,
        _ => Rights::Policy,
    }
}

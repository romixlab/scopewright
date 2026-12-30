//! The gate: every call through [Served](crate::Served) asks the actors first, and a device call that acts on
//! hardware leaves what let it run for the act its device writes.

#[path = "../../sw_calls/src/args.rs"]
mod args;

pub(crate) use args::Args;

use crate::data_asks;
use crate::data_shown::Shown;
use crate::far_reads::{self, Reading};
use crate::held;
use crate::marks;
use crate::process::Process;
use crate::reaching::{self, Asks, CLOSING};
use crate::read_only;
use crate::sending;
use crate::state::Session;
use crate::tiling;
use crate::working as works;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_actors::{ArgsShown as _, Call, Connection, Device, Named, ProjectKey, Rights, Ruling, clipped, counted};
use sw_api_types::{
    ARGS_TEXT_MAX, ActViewOwned, ActorId, ActorKind, Authority, Effects, OutcomeOwned, PATH_MAX, RoleOwned, SessionTime, TimeRange,
};
use sw_data::seen::Mark;
use sw_script_api::ScriptRunId;
use sw_session_host::lock::locked;
use sw_tree::slots::Loaded;
use wire_weaver::authorize::{Access, Authorize, Denied, Mounted, Pending, Resource, Verdict};
use wire_weaver::call::Error;
use wire_weaver::slot::MountBackend as _;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use wire_weaver::{CallContext, Principal};
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned};

/// Most rulings kept for device calls on their way to the device; one more drops the oldest, whose act is then
/// written without them.
pub const BINDINGS_MAX: usize = 256;

/// The effects that make a device call an act on the Who track.
const ACTING: Effects = Effects::ACTUATE
    .union(Effects::RESET)
    .union(Effects::DESTRUCTIVE)
    .union(Effects::PERMANENT)
    .union(Effects::PERSIST)
    .union(Effects::OUTBOUND)
    .union(Effects::UNPROTECT);

/// The calls of `actors` that give rights: only a person may make them, whatever the policy says.
const GIVES: [&str; 5] = ["set_policy", "grant", "answer", "resume", "silence"];

/// The calls outside `actors` that a person alone may make, whatever the policy says: what they show or send may be more
/// than the actor was given (PLAT-79, PLAT-80), runs another program (DATA-1), takes what every project uses for good
/// (DATA-8), takes the guard off a device (SCR-10), says how the window plays or
/// what this PC plays by itself (SCR-13).
const PERSON_ONLY: [(&str, &str); 14] = [
    ("areas", "give"),
    ("reports", "set"),
    ("reports", "save"),
    ("reports", "issue"),
    ("reports", "send"),
    ("reports", "open"),
    ("data", "open_outside"),
    ("data", "rename_on_pc"),
    ("data", "remove_on_pc"),
    ("scripts", "leave_unguarded"),
    ("scripts.start", "set"),
    ("view", "next"),
    ("view", "set_play"),
    ("view", "take_over"),
];

/// The calls of `actors` that only take rights away: any actor may make them, whatever the policy says, but a stop that
/// ends the run of a script a person started ([ON_A_RUN]).
const TAKES_AWAY: [&str; 2] = ["stop", "revoke"];

/// The commands that end or hold a run of a script. For anyone but a person they count as acting on a device when a
/// person started the run: what it holds on or does to a device changes with it.
const ON_A_RUN: [&str; 2] = ["scripts.stop", "scripts.pause"];

/// The command that stops an actor, or all: it ends the runs of the scripts among them, so it counts as [ON_A_RUN] does.
const STOPS: &str = "actors.stop";

/// The commands a call for no project may still make: they lead to one, or stop what runs. `guide` and
/// `describe` of an agent's connection call nothing here.
const FREE: [&str; 8] = [
    "session.list",
    "session.attach",
    "session.open",
    "session.new",
    "session.demo",
    "actors.me",
    "actors.stop",
    "actors.revoke",
];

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
        self.ruled(cx, (resource, &Args::of(resource)))
    }
}

impl Gate {
    /// The verdict on the call of `cx` to `resource` with `args`.
    fn ruled(&self, cx: &CallContext, (resource, args): (&Resource<'_>, &Args<'_>)) -> Verdict {
        let (mut asked, session) = match Asked::of(&self.process, cx, (resource, args)) {
            Ok(asked) => asked,
            Err(refused) => return Verdict::Deny(Denied::because(refused.to_string())),
        };
        let mut check = marks::gate_check(asked.path());
        if asked.changes_read_only(session.as_deref()) {
            return Verdict::Deny(Denied::because(read_only::REFUSED.to_owned()));
        }
        let effects = self.process.export_modules.judged(asked.declared, &asked.path, || args.whole());
        let effects = crate::data_steps::judged(&self.process, (effects, &asked.path), || args.whole());
        let effects = crate::program_starts::judged(&self.process, (effects, &asked.path), || args.whole());
        let effects = crate::level_choice::judged(effects, device_item(resource), || args.whole());
        let sent_to = crate::data_recipes::sent_to(&self.process, session.as_deref(), &asked.path, || args.full());
        let effects = crate::data_recipes::judged(effects, sent_to.as_deref());
        asked.payload.extend_from_slice(sending::mark(&asked.path, effects));
        asked.key.module = sent_to.or_else(|| sending::named(&asked.path, || args.full()));
        let call = Call {
            connection: Connection(cx.connection.0),
            device: asked
                .role
                .as_deref()
                .map_or(Device::App, |name| Device::Role { name, key: asked.device.as_deref() }),
            path: &asked.path,
            args,
            project: asked.project.map(|key| Named { key, name: &asked.name }),
            once: asked.once,
            effects,
            rights: asked.rights,
            instructions: &asked.instructions,
            reads: asked.reads.as_ref().map(|reading| reading.file.as_path()),
            says: &asked.says,
        };
        let ruling = self.process.actors.rule(&call, asked.start);
        marks::ruled(&mut check, &ruling);
        match ruling {
            Ruling::Allow { actor, via } => asked.bind(&self.process, actor, None, via),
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
    /// What it is let run on: the device's key, for a slot as [let_on] names it.
    let_on: Option<String>,
    path: String,
    /// Its arguments as an act shows them; empty for a call that leaves none.
    args: String,
    /// The project the call is for, fixed here for good, and its name; `None` for a call of [FREE] that names none from a
    /// caller whose default closed.
    project: Option<ProjectKey>,
    name: String,
    /// A yes counts for the caller's later calls like it.
    once: bool,
    /// What the call declares; the actors count it by who calls.
    declared: Effects,
    /// What the call counts as for an agent.
    effects: Effects,
    rights: Rights,
    /// A device call that acts on hardware: it gets an act.
    acting: bool,
    key: BindingKey,
    /// The bytes a device call carries, which its device must get; for one that may start a program its [mark](sending::mark).
    payload: Vec<u8>,
    /// It leaves what let it run: a device call for its device to compare, a [reaching::is_checked] one for
    /// [reaching::checked], one that may start a program for its command to look at again ([sending]).
    bound: bool,
    /// The files it writes that agents follow as instructions.
    instructions: Vec<String>,
    /// The file outside the app's folders that it reads for an agent on another PC.
    reads: Option<Reading>,
    /// What it asks, in words.
    says: String,
    pub(crate) start: SessionTime,
}

/// What a call reaches.
struct Reached {
    /// The role of the device, `None` for an app command.
    role: Option<String>,
    /// The hub's key of that device; `None` for one not from the hub.
    device: Option<String>,
    /// What it is let run on: the device's key, for a slot as [let_on] names it.
    let_on: Option<String>,
    path: String,
    /// It is in a slot of the device.
    is_slot: bool,
}

impl Reached {
    fn of(process: &Process, resource: &Resource<'_>) -> Self {
        let at = resource.mount.and_then(device_index);
        let (role, device) = at.and_then(|at| seat(process, at)).unzip();
        let device = device.flatten();
        match at.and_then(|at| process.devices.inner_at(at)) {
            Some((name, loaded)) => Self {
                let_on: let_on(device.as_deref(), &loaded.presence()),
                path: path_of(resource, Some(&name)),
                role,
                device,
                is_slot: true,
            },
            None => Self {
                let_on: device.clone(),
                path: path_of(resource, role.as_deref()),
                role,
                device,
                is_slot: false,
            },
        }
    }

    /// Whether the call of `resource` to it needs no project.
    fn is_free(&self, resource: &Resource<'_>) -> bool {
        self.role.is_none() && (resource.access == Access::Introspect || FREE.contains(&self.path.as_str()))
    }
}

impl Asked {
    /// The call of `resource` with `args` and the session it is for.
    ///
    /// # Errors
    ///
    /// The project it names closed, or it needs one, names none and its caller's default closed; or [data_asks::ruled]
    /// refuses it.
    fn of(
        process: &Arc<Process>,
        cx: &CallContext,
        (resource, args): (&Resource<'_>, &Args<'_>),
    ) -> Result<(Self, Option<Arc<Session>>), Error> {
        let reached = Reached::of(process, resource);
        let is_free = reached.is_free(resource);
        let Reached { role, device, let_on, path, is_slot } = reached;
        // Whatever the call reads of its project from here on, up to the command, is of this one.
        let (project, session) = project_of(process, cx, is_free)?.unzip();
        let cx = &works::fixed_to(cx, project);
        let is_on_a_persons_run = role.is_none() && is_on_a_persons_run(process, cx, (&path, args));
        let declared = declared(resource, is_on_a_persons_run);
        let effects = counted(declared);
        // An item of a sink is part of the sink's open, which has the act.
        let on_device = role.is_some() && !sink_item(resource);
        let acting = on_device && effects.bits() & ACTING.bits() != 0;
        let instructions = reaching::instructions(process, cx, (&path, args));
        let asks = asks(process, cx, (resource, &path, args));
        let by_itself = match rights_here(resource, asks != Asks::No, is_on_a_persons_run) {
            Rights::Policy => reaching::harmless(process, cx, (&path, args)).map_or(Rights::Policy, Rights::Settled),
            rights => rights,
        };
        let on_data = data_asks::ruled(process, cx, (&path, args)).map_err(Error::denied)?;
        let shown = Shown::of(process, cx, (&path, args), (on_data, &instructions));
        let finds_leave = is_bound(on_device.then_some(declared), &path, &instructions) || (is_slot && is_for_module(resource));
        let bound = shown.is_bound(&path, finds_leave);
        let mut payload = payload(resource, role.is_some());
        payload.extend_from_slice(&shown.mark);
        let asked = Asked {
            project,
            name: session.as_ref().map(|session| session.info().name.to_string()).unwrap_or_default(),
            let_on,
            device,
            rights: on_data.rights(by_itself),
            once: asks == Asks::Once,
            args: args.kept(bound),
            acting,
            key: BindingKey::of(cx, resource.access, &path),
            payload,
            bound: bound || sending::is_checked(&path),
            instructions,
            reads: far_reads::asked(process, cx, (&path, args)).filter(|_| role.is_none()),
            says: said(process, cx, (&path, args), session.as_deref()).unwrap_or_else(|| {
                sw_pictures::says(&path, || args.whole(), sw_recording::firmware::says(&**process, &path, || args.whole(), shown.says))
            }),
            role,
            path,
            declared,
            effects,
            start: process.clock.now(),
        };
        Ok((asked, session))
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// Whether the project the call is for is still open.
    pub(crate) fn is_open(&self, process: &Process) -> bool {
        self.project.is_none_or(|key| process.project(key).is_some())
    }

    /// Whether the call would change `session`, the one it is for, while that follows a project another process writes.
    fn changes_read_only(&self, session: Option<&Session>) -> bool {
        let read = self.effects == Effects::READ;
        read_only::refuses(&self.path, read, self.acting) && session.is_some_and(Session::read_only)
    }

    /// Notes what the person's yes lets the caller do from now on.
    pub(crate) fn allow(&self, process: &Process) {
        if self.once {
            locked(&process.works).allow_shared(Connection(self.key.connection));
        }
    }

    /// What lets the call run: in its project, whose key goes with it.
    fn verdict(&self) -> Verdict {
        self.project.map_or(Verdict::Allow, |key| Verdict::AllowFor(Principal(key.to_bits())))
    }

    /// Lets the call run and notes that it does, and leaves what let it run for the device's act.
    pub(crate) fn bind(self, process: &Process, actor: ActorId, approver: Option<ActorId>, via: Authority) -> Verdict {
        let verdict = self.verdict();
        far_reads::lets(process, (self.key.connection, self.key.trace), self.reads);
        if let Some(project) = self.project.filter(|_| !FREE.contains(&self.path.as_str())) {
            let connection = Connection(self.key.connection);
            locked(&process.works).note(connection, project);
            if self.declared != Effects::READ {
                process.acted(connection, project.session);
            }
        }
        if !self.bound {
            return verdict;
        }
        let binding = Binding {
            actor,
            approver,
            via,
            start: self.start,
            args: self.args,
            effects: self.effects,
            acting: self.acting,
            device: self.let_on,
            payload: self.payload,
            project: self.project,
            instructions: self.instructions,
        };
        locked(&process.bindings).put(self.key, binding);
        verdict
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
            args: self.args,
            effects: self.effects,
            acting: true,
            device: self.let_on,
            payload: self.payload,
            project: self.project,
            instructions: self.instructions,
        };
        // Of the project it was for alone: once that closed there is nowhere to write it.
        if let Some(session) = self.project.and_then(|key| process.project(key)) {
            session.record(binding.act(self.role.as_deref(), &self.path, process.clock.now(), outcome));
        }
    }
}

/// What let a call run, from the gate to the act its device writes or to the command itself.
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
    /// What it was let run on: the device's key, for a slot as [let_on] names it.
    device: Option<String>,
    /// The bytes it was let carry.
    payload: Vec<u8>,
    /// The project it was asked for.
    pub(crate) project: Option<ProjectKey>,
    /// The files it was let write that agents follow as instructions.
    instructions: Vec<String>,
}

impl Binding {
    /// Whether it let run the call that carries `payload` to the device of `device`.
    fn lets(&self, device: Option<&str>, payload: &[u8]) -> bool {
        self.device.as_deref() == device && self.payload == payload
    }

    /// Whether a person approved the call for another project than `project`, which the call runs in.
    pub(crate) fn left(&self, project: ProjectKey) -> bool {
        matches!(self.via, Authority::Approval(_)) && self.project != Some(project)
    }

    /// Whether a person approved it.
    pub(crate) fn is_a_persons(&self) -> bool {
        matches!(self.via, Authority::Approval(_))
    }

    /// Whether it let the call carry `payload`.
    pub(crate) fn carries(&self, payload: &[u8]) -> bool {
        self.payload == payload
    }

    /// Whether it let the call run on the state of `mark`, whatever else it carries.
    pub(crate) fn is_on(&self, mark: &Mark) -> bool {
        self.payload.starts_with(mark.as_bytes())
    }

    /// Whether a person approved the call with each of `files` before them.
    pub(crate) fn allows(&self, files: &[String]) -> bool {
        matches!(self.via, Authority::Approval(_)) && files.iter().all(|file| self.instructions.contains(file))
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

/// Which call a binding is for: the connection, the caller's trace, what it does, the path and, for one that may start a program, its module or format.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BindingKey {
    connection: u32,
    trace: Option<[u8; 16]>,
    access: Access,
    path: String,
    /// The module whose step the call tries or the format it exports, so that no call finds the leave of one of another program.
    module: Option<String>,
}

impl BindingKey {
    /// The same for a try of a step of `module`, or an export to the format of that name.
    pub(crate) fn with_module(self, module: &str) -> Self {
        Self { module: Some(module.to_owned()), ..self }
    }

    pub(crate) fn of(cx: &CallContext, access: Access, path: &str) -> Self {
        let trace = cx.trace.map(|trace| trace.trace_id.0);
        Self {
            connection: cx.connection.0,
            trace,
            access,
            path: path.to_owned(),
            module: None,
        }
    }
}

/// The bindings of the calls the gate let through, oldest first, at most [BINDINGS_MAX].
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

    /// What let the call of `key` run, which carries `payload` and writes the instruction files `files`, and no other; taken
    /// out.
    pub(crate) fn take_exact(&mut self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        let is_it = |(k, binding): &(BindingKey, Binding)| k == key && binding.carries(payload) && binding.instructions == files;
        let at = self.queue.iter().position(is_it)?;
        self.queue.remove(at).map(|(_, binding)| binding)
    }

    /// What let the call of `key` run, which carries `payload` and writes the instruction files `files`, or else another
    /// call of `key`; taken out.
    pub(crate) fn take_like(&mut self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        let is_like = |(k, binding): &(BindingKey, Binding)| k == key && binding.carries(payload) && binding.instructions == files;
        let like = self.queue.iter().position(is_like);
        let at = like.or_else(|| self.queue.iter().position(|(k, _)| k == key))?;
        self.queue.remove(at).map(|(_, binding)| binding)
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

/// Whether the call at `path` finds what let it run: one of `on_device` effects on a device, one that checks its leave again, or
/// one that writes `instructions`. A device call that acts declares more than a read, so it is one too.
fn is_bound(on_device: Option<Effects>, path: &str, instructions: &[String]) -> bool {
    on_device.is_some_and(|declared| declared != Effects::READ) || reaching::is_checked(path) || !instructions.is_empty()
}

/// Whether the call of `resource` to a slot of a device is for the one API it was made for, whatever it declares: a call or a
/// write. [crate::acting] refuses one that finds no leave, as the next API may have another item at its path (DEV-40).
fn is_for_module(resource: &Resource<'_>) -> bool {
    matches!(resource.access, Access::Call | Access::Write) && !sink_item(resource)
}

/// The project the call of `cx` is for; `None` for a call that `is_free` to have none and names none.
///
/// # Errors
///
/// The project it names closed, or it needs one, names none and its caller's default closed.
fn project_of(process: &Process, cx: &CallContext, is_free: bool) -> Result<Option<works::Fixed>, Error> {
    match process.fixed(cx) {
        Ok(fixed) => Ok(Some(fixed)),
        Err(_) if is_free && cx.principal.is_none() => Ok(None),
        Err(refused) => Err(refused),
    }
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

/// The model of the device `resource` goes to and the path in it; `None` for an app command or a device without one.
fn device_item<'r>(resource: &Resource<'r>) -> Option<(&'r ApiBundleOwned, &'r [u32])> {
    let mount = resource.mount?;
    Some((mount.api?, resource.path?.get(mount.api_path.len()..)?))
}

/// The dotted path of a call on the device under `role`, or on a slot of it, `<role>.<slot>`, at `path` in its API `api`:
/// `devices.pw0.plug.vbus_cycle`; item ids stand in for names the model doesn't have.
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

/// What a call of `resource` declares: a read changes nothing, and one `is_on_a_persons_run` acts.
fn declared(resource: &Resource<'_>, is_on_a_persons_run: bool) -> Effects {
    let declared = match resource.access {
        Access::Read | Access::Observe | Access::Introspect => Effects::READ,
        Access::Call | Access::Write | Access::Stream => resource.effects(),
    };
    if is_on_a_persons_run {
        declared.union(Effects::ACTUATE)
    } else {
        declared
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

/// What decides a call of `resource`: the person where it `asks`, the policy for a stop that `ends_a_persons_run`, else
/// what the command is by itself.
fn rights_here(resource: &Resource<'_>, asks: bool, ends_a_persons_run: bool) -> Rights {
    match rights(resource) {
        _ if asks => Rights::Asks,
        Rights::TakesAway if ends_a_persons_run => Rights::Policy,
        rights => rights,
    }
}

/// What the question about the call at `path` with `args` says of the files it deletes from `session`; `None` for another call,
/// and for one of a person, who is not asked.
#[cfg(not(target_arch = "wasm32"))]
fn said(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>), session: Option<&Session>) -> Option<String> {
    let session = session.filter(|_| path == reaching::FREEING && !process.is_person(sw_session_host::calls::connection(cx)))?;
    Some(crate::freeing::says(session, args.whole()))
}

/// The browser keeps no project file to free.
#[cfg(target_arch = "wasm32")]
fn said(_: &Process, _: &CallContext, _: (&str, &Args<'_>), _: Option<&Session>) -> Option<String> {
    None
}

/// Whether the caller of `cx`, who is no person, ends or holds a run that a person started with the call at `path`. A close
/// ends the runs of the project; one that loses unsaved work asks by [reaching::asks].
/// Arguments that cannot be read count as naming one.
fn is_on_a_persons_run(process: &Process, cx: &CallContext, (path, args): (&str, &Args<'_>)) -> bool {
    let (is_stop, closes) = (path == STOPS, path == CLOSING);
    if !is_stop && !closes && !ON_A_RUN.contains(&path) {
        return false;
    }
    if process.actors.me(Connection(cx.connection.0)).is_ok_and(|caller| caller.kind == ActorKind::Person) {
        return false;
    }
    if closes {
        let session = process.session(cx).ok().map(|session| session.id);
        let runs = session.map(|session| process.scripts.runs.running(Some(session))).unwrap_or_default();
        return runs.iter().any(|run| is_a_person(process, run.started_by));
    }
    let Ok(args) = serde_json::from_str::<Value>(args.text()) else {
        return true;
    };
    if is_stop {
        stops_a_persons_run(process, cx, args.get("actor"))
    } else {
        is_of_a_person(process, args.get("run"))
    }
}

/// Whether `run`, as a call names it, is one a person started. One that is not known has nothing to stop.
fn is_of_a_person(process: &Process, run: Option<&Value>) -> bool {
    let run = run.and_then(Value::as_u64).and_then(|run| u32::try_from(run).ok());
    let Some(run) = run else { return true };
    process.scripts.runs.of(ScriptRunId(run)).is_some_and(|of| is_a_person(process, of.started_by))
}

/// Whether a stop of `actor`, as the caller of `cx` names it, ends a run that a person started; none named stops all. An
/// actor the caller does not see is none of them: the stop leaves it alone.
fn stops_a_persons_run(process: &Process, cx: &CallContext, actor: Option<&Value>) -> bool {
    let seen = process.actors.seen_by(Connection(cx.connection.0));
    let runs_for_one = |script: ActorId| {
        let starter = process.actors.acts_for(script).filter(|_| seen.has(script));
        starter.is_some_and(|starter| is_a_person(process, starter))
    };
    match actor {
        None | Some(Value::Null) => process.actors.list().iter().any(|actor| runs_for_one(actor.id)),
        Some(actor) => id_of(actor).is_none_or(|actor| runs_for_one(ActorId(actor))),
    }
}

/// The number `id` is: as JSON tells it, a string beyond 2^53.
fn id_of(id: &Value) -> Option<u64> {
    id.as_u64().or_else(|| id.as_str()?.parse().ok())
}

/// Whether `actor` is a person; one that is not known any more counts as one.
pub(crate) fn is_a_person(process: &Process, actor: ActorId) -> bool {
    process.actors.get(actor).is_none_or(|info| info.kind == ActorKind::Person)
}

/// The role of the device at `at`, and the hub's key of the device it has or, while it is unplugged, had last.
pub(crate) fn seat(process: &Process, at: u32) -> Option<(String, Option<String>)> {
    let (role, mounted) = process.devices.seat_of(at)?;
    let key = mounted.unwrap_or_else(|| process.actors.device_of(&role));
    Some((role, key))
}

/// What a call to a slot of the device of `key` is let run on: the device with the API that `slot` says is loaded there, so
/// that a call for one module never runs on the next (DEV-40).
pub(crate) fn let_on(key: Option<&str>, slot: &MountPresenceOwned) -> Option<String> {
    let loaded = Loaded::of(slot).map_or_else(|| "nothing".to_owned(), |loaded| loaded.mark());
    Some(format!("{} {loaded}", key.unwrap_or_default()))
}

/// Whether the call of `resource` at `path` with `args` asks the person even where the policy allows it.
fn asks(process: &Process, cx: &CallContext, (resource, path, args): (&Resource<'_>, &str, &Args<'_>)) -> Asks {
    match tiling::is_checked(path) {
        true if tiling::asks(process, cx, (path, &payload(resource, true))) => Asks::EachTime,
        true => Asks::No,
        false => reaching::asks(process, cx, (path, args)),
    }
}

/// How the call touches the actors' rights: the `actors` commands that give or take them pass hard rules, not the
/// policy.
fn rights(resource: &Resource<'_>) -> Rights {
    let Some(items) = resource.items else {
        return Rights::Policy;
    };
    let Some((item, area)) = items.split_last() else {
        return Rights::Policy;
    };
    let is_of = |path: &str| area.iter().map(|step| step.ident).eq(path.split('.'));
    match item.ident {
        item if is_of("actors") && GIVES.contains(&item) => Rights::Gives,
        item if is_of("actors") && TAKES_AWAY.contains(&item) => Rights::TakesAway,
        item if PERSON_ONLY.iter().any(|(area, only)| *only == item && is_of(area)) => Rights::Gives,
        _ => Rights::Policy,
    }
}

#[cfg(test)]
mod tests;

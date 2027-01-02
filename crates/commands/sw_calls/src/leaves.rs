//! What the gate leaves for the calls it let through, until the command or the device's act takes it out.

use std::collections::VecDeque;
use std::sync::Mutex;
use sw_actors::{ProjectKey, clipped};
use sw_api_types::{ARGS_TEXT_MAX, ActViewOwned, ActorId, Authority, Effects, OutcomeOwned, PATH_MAX, RoleOwned, SessionTime, TimeRange};
use sw_data::seen::Mark;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use ww_api::prelude::MaxLen;

/// Most rulings kept for device calls on their way to the device; one more drops the oldest, whose act is then
/// written without them.
pub const BINDINGS_MAX: usize = 256;

/// Why a call ends whose program had no network when it was judged.
pub const SENDS_NOW: &str = "the program got the network since the call was judged: call again";

/// What the gate leaves for a call it judged as one that sends its data away, in the place of what a device call carries.
const SENDS: &[u8] = b"outbound";

/// What the gate leaves for a call that `sends` its data away, or does not.
pub const fn carried(sends: bool) -> &'static [u8] {
    if sends { SENDS } else { &[] }
}

/// What let a call run, from the gate to the act its device writes or to the command itself.
#[derive(Debug, Clone)]
pub struct Binding {
    /// Who called.
    pub actor: ActorId,
    /// The person who approved it, if one was asked.
    pub approver: Option<ActorId>,
    /// What let it run.
    pub via: Authority,
    /// When the gate was asked.
    pub start: SessionTime,
    /// Its arguments as an act shows them.
    pub args: String,
    /// What it counts as.
    pub effects: Effects,
    /// The call acts on hardware: it gets an act.
    pub acting: bool,
    /// What it was let run on: the device's key, for a slot with the API loaded there.
    pub device: Option<String>,
    /// The bytes it was let carry.
    pub payload: Vec<u8>,
    /// The project it was asked for.
    pub project: Option<ProjectKey>,
    /// The files it was let write that agents follow as instructions.
    pub instructions: Vec<String>,
}

impl Binding {
    /// Whether it let run the call that carries `payload` to the device of `device`.
    pub(crate) fn lets(&self, device: Option<&str>, payload: &[u8]) -> bool {
        self.device.as_deref() == device && self.payload == payload
    }

    /// Whether a person approved the call for another project than `project`, which the call runs in.
    pub fn left(&self, project: ProjectKey) -> bool {
        matches!(self.via, Authority::Approval(_)) && self.project != Some(project)
    }

    /// Whether a person approved it.
    pub fn is_a_persons(&self) -> bool {
        matches!(self.via, Authority::Approval(_))
    }

    /// Whether it let the call carry `payload`.
    pub fn carries(&self, payload: &[u8]) -> bool {
        self.payload == payload
    }

    /// Whether it let the call run on the state of `mark`, whatever else it carries.
    pub fn is_on(&self, mark: &Mark) -> bool {
        self.payload.starts_with(mark.as_bytes())
    }

    /// Whether a person approved the call with each of `files` before them.
    pub fn allows(&self, files: &[String]) -> bool {
        matches!(self.via, Authority::Approval(_)) && files.iter().all(|file| self.instructions.contains(file))
    }

    /// The act of the call at `path` on the device under `role`, ended at `end` with `outcome`.
    pub fn act(&self, role: Option<&str>, path: &str, end: SessionTime, outcome: OutcomeOwned) -> ActViewOwned {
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
pub struct BindingKey {
    /// The connection it came on.
    pub connection: u32,
    /// The caller's trace.
    pub trace: Option<[u8; 16]>,
    access: Access,
    path: String,
    /// The module whose step the call tries or the format it exports, so that no call finds the leave of one of another program.
    pub module: Option<String>,
}

impl BindingKey {
    /// The same for a try of a step of `module`, or an export to the format of that name.
    pub fn with_module(self, module: &str) -> Self {
        Self { module: Some(module.to_owned()), ..self }
    }

    /// The key of the call of `cx` that does `access` at `path`.
    pub fn of(cx: &CallContext, access: Access, path: &str) -> Self {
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
pub struct Bindings {
    queue: VecDeque<(BindingKey, Binding)>,
}

impl Bindings {
    /// Keeps what let the call of `key` run; one past the most kept drops the oldest.
    pub fn put(&mut self, key: BindingKey, binding: Binding) {
        if self.queue.len() >= BINDINGS_MAX {
            self.queue.pop_front();
        }
        self.queue.push_back((key, binding));
    }

    /// What let the call of `key` run, which carries `payload` to the device of `device`; taken out.
    pub fn take(&mut self, key: &BindingKey, device: Option<&str>, payload: &[u8]) -> Leave {
        let lets = |(k, binding): &(BindingKey, Binding)| k == key && binding.lets(device, payload);
        if let Some((_, binding)) = self.queue.iter().position(lets).and_then(|at| self.queue.remove(at)) {
            return Leave::Given(binding);
        }
        let other = self.queue.iter().position(|(k, _)| k == key).and_then(|at| self.queue.remove(at));
        other.map_or(Leave::Unasked, |(_, binding)| Leave::Other(binding))
    }

    /// What let the call of `key` run, which carries `payload` and writes the instruction files `files`, and no other; taken
    /// out.
    pub fn take_exact(&mut self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        let is_it = |(k, binding): &(BindingKey, Binding)| k == key && binding.carries(payload) && binding.instructions == files;
        let at = self.queue.iter().position(is_it)?;
        self.queue.remove(at).map(|(_, binding)| binding)
    }

    /// What let the call of `key` run, which carries `payload` and writes the instruction files `files`, or else another
    /// call of `key`; taken out.
    pub fn take_like(&mut self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        let is_like = |(k, binding): &(BindingKey, Binding)| k == key && binding.carries(payload) && binding.instructions == files;
        let like = self.queue.iter().position(is_like);
        let at = like.or_else(|| self.queue.iter().position(|(k, _)| k == key))?;
        self.queue.remove(at).map(|(_, binding)| binding)
    }
}

/// The bindings of a process as a command sees them: it takes out what the gate left for its call, and puts none in.
#[derive(Clone, Copy)]
pub struct Leaves<'a>(&'a Mutex<Bindings>);

impl<'a> Leaves<'a> {
    /// Those in `bindings`.
    pub const fn of(bindings: &'a Mutex<Bindings>) -> Self {
        Self(bindings)
    }

    /// [Bindings::take].
    pub fn take(self, key: &BindingKey, device: Option<&str>, payload: &[u8]) -> Leave {
        locked(self.0).take(key, device, payload)
    }

    /// [Bindings::take_exact].
    pub fn take_exact(self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        locked(self.0).take_exact(key, payload, files)
    }

    /// [Bindings::take_like].
    pub fn take_like(self, key: &BindingKey, payload: &[u8], files: &[String]) -> Option<Binding> {
        locked(self.0).take_like(key, payload, files)
    }
}

/// What the gate left for a call that reached its device.
pub enum Leave {
    /// The call may run on this device.
    Given(Binding),
    /// The gate let it run on another device, so not on this one.
    Other(Binding),
    /// The gate leaves nothing for such a call: a read, an item of an open sink.
    Unasked,
}

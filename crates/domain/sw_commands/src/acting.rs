//! A mounted device seen through the process: a call the gate let act on hardware leaves its act on the Who track of
//! the caller's session, a call on an I2C bus its transaction on the bus's track there (I2C-2), and a UART port's
//! `configure` its line (UART-2). A setting written to a sound card tells that the sources changed: its format says
//! how many channels it records (TL-296).

use crate::gate::{Binding, BindingKey, Leave, device_path, let_on};
use crate::held::{DEVICE_MOVED, MODULE_MOVED};
use crate::marks;
use crate::process::Process;
use crate::state::Session;
use crate::working::{PROJECT_CLOSED, denied};
use futures_lite::future::or;
use std::sync::{Arc, Weak};
use sw_actors::{ProjectKey, clipped};
use sw_api::DeviceChanged;
use sw_api_types::{OutcomeOwned, REASON_MAX, SessionTime, TimeRange};
use sw_devices::{SOUND_KEY_PREFIX, SharedStreams, request_built_for};
use sw_i2c::{Answered, BusCall};
use sw_recording::lines::{configure_of, configured};
use sw_recording::sources::sound_of;
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_session_host::mounts::Seated;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, Written, write_error};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::{BuiltFor, MountBackend};
use wire_weaver::ww_api::mount::{ApiTag, MountPresenceOwned};
use wire_weaver::{CallContext, Principal};
use ww_self::ApiBundleOwned;
use ww_self::expr::to_expr;
use ww_si::Nanos;

/// A device mounted under a role, or a slot of it (DEV-40); requests go to `inner`.
struct Acting {
    inner: Arc<dyn MountBackend>,
    /// The process; a device outliving it forwards its requests without acts.
    process: Weak<Process>,
    /// The entry of `devices`: the role, or `<role>.<slot>`.
    name: String,
    role: String,
    /// The hub's key of the device; `None` for one not from the hub.
    key: Option<String>,
}

/// `backend`, which came from the hub, as the process mounts it as `seated`: a slot of a device keeps no lines, tracks or
/// sound of the role, as those are the device's own.
pub(crate) fn around(backend: Arc<dyn MountBackend>, process: &Arc<Process>, seated: Seated<'_>) -> Arc<dyn MountBackend> {
    if !seated.is_slot() {
        return device(backend, process, seated.role, Some(seated.key));
    }
    Arc::new(Acting {
        inner: Arc::new(SharedStreams::new(backend)),
        process: Arc::downgrade(process),
        name: seated.name.to_owned(),
        role: seated.role.to_owned(),
        key: Some(seated.key.to_owned()),
    })
}

/// `backend`, the device of `key` when it came from the hub, as the process mounts it under `role`: each of its streams
/// is opened once for all who read it (DEV-37). A sound card shares its samples itself.
pub(crate) fn device(backend: Arc<dyn MountBackend>, process: &Arc<Process>, role: &str, key: Option<&str>) -> Arc<dyn MountBackend> {
    let is_card = key.is_some_and(|key| key.starts_with(SOUND_KEY_PREFIX));
    let inner = if is_card { backend } else { Arc::new(SharedStreams::new(backend)) };
    Arc::new(Acting {
        inner,
        process: Arc::downgrade(process),
        name: role.to_owned(),
        role: role.to_owned(),
        key: key.map(str::to_owned),
    })
}

impl ByPath for Acting {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.act(cx, None, path, op)
    }
}

/// What a call means for the lines, sound and buses of its role; nothing for a call to a slot, as those are the device's own.
#[derive(Default)]
struct Own {
    /// The path of the UART port the call configures.
    line: Option<Vec<u32>>,
    /// It is a setting of a sound card.
    sets_card: bool,
    /// The call on an I2C bus, with its arguments.
    i2c: Option<(BusCall, Vec<u8>)>,
}

/// The arguments of `op`, if it is a method's call.
fn args_of(op: &PathOp) -> Option<Vec<u8>> {
    if let PathOp::Call(args) = op.innermost() {
        Some(args.clone())
    } else {
        None
    }
}

impl MountBackend for Acting {
    fn presence(&self) -> MountPresenceOwned {
        self.inner.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.inner.presence_changes()
    }

    fn api_tag(&self) -> Option<ApiTag> {
        self.inner.api_tag()
    }

    fn request_for<'a>(
        &'a self,
        cx: &'a CallContext,
        built_for: BuiltFor,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.act(cx, Some(built_for), path, op)
    }
}

impl Acting {
    /// Whether it is a slot of the device and not the device itself.
    fn is_slot(&self) -> bool {
        self.name != self.role
    }

    /// Does `op` at `path` for the API it was `built_for`, not compared where that is `None`, and leaves its act.
    fn act<'a>(
        &'a self,
        cx: &'a CallContext,
        built_for: Option<BuiltFor>,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let Some(process) = self.process.upgrade() else {
            return request_built_for(&*self.inner, cx, built_for, path, op);
        };
        let api = self.inner.api();
        let text = device_path(&self.name, api.as_deref(), path);
        let let_on = self.let_on();
        let let_run = process.session(cx).and_then(|session| {
            let project = session.key();
            let binding = self.leave((&process, let_on.as_deref()), (&session, project), cx, &op, &text)?;
            Ok((session, project, binding))
        });
        let (session, project, binding) = match let_run {
            Ok(let_run) => let_run,
            Err(denied) => {
                // a path of another API has another name here, so its leave is not found: it says that the API changed
                let changed = built_for.and_then(|built_for| built_for.check(self.inner.api_tag(), None).err());
                return Box::pin(core::future::ready(Err(changed.map_or(denied, Error::from))));
            }
        };
        // The gate's principal is the project; a device is told who approved the call.
        let mut to_device = *cx;
        to_device.principal = binding.as_ref().and_then(|binding| binding.approver).map(|by| Principal(by.0));
        let binding = binding.filter(|binding| binding.acting);
        let writes = matches!(op.innermost(), PathOp::Write(_));
        let changes = changed_by(&op, api.as_deref(), path);
        let Own { line, sets_card, i2c } = self.own(&process, api.as_deref(), path, &op);
        Box::pin(async move {
            let sent = process.clock.now();
            let span = marks::device_call(&text);
            let ends = async {
                session.ended(project).await;
                Err(denied(PROJECT_CLOSED))
            };
            let asks = self.sent((let_on.as_deref(), built_for), &to_device, path, op);
            let answer = span
                .in_future_with(or(asks, ends), |span, answer| {
                    marks::device_call_ended(span, answer.as_ref().err());
                })
                .await;
            let answered = process.clock.now();
            if let Some(port) = line {
                configured(&process.lines, &self.role, port, &answer);
            }
            let refused = if writes { refusal(&answer, api.as_deref(), path) } else { None };
            let outcome = outcome(&answer, refused);
            if sets_card && outcome == OutcomeOwned::Ok {
                process.note(ChangeKind::Sources);
            }
            if let Some(written) = changes.filter(|_| outcome == OutcomeOwned::Ok) {
                changed(&process, cx, &text, written.as_ref());
            }
            if let Some((call, args)) = i2c.filter(|_| !is_changed(&answer)) {
                transcribe(&session, (&self.role, call), &args, &answer, (sent, answered));
            }
            let Some(binding) = binding else {
                return answer;
            };
            session.record(binding.act(Some(&self.role), &text, answered, outcome));
            answer
        })
    }

    /// What the call `op` at `path` of `api` means for its role.
    fn own(&self, process: &Process, api: Option<&ApiBundleOwned>, path: &[u32], op: &PathOp) -> Own {
        if self.is_slot() {
            return Own::default();
        }
        Own {
            line: configure_of(api, path),
            sets_card: matches!(op.innermost(), PathOp::Write(_)) && sound_of(process, &self.role).is_some(),
            i2c: api.and_then(|api| sw_i2c::bus_call(api, path)).zip(args_of(op)),
        }
    }

    /// The answer to `op`, which was let run on `let_on`: what was let run on one module never reaches the next one in the
    /// slot, and what was `built_for` one API never another.
    async fn sent(
        &self,
        (let_on, built_for): (Option<&str>, Option<BuiltFor>),
        cx: &CallContext,
        path: &[u32],
        op: PathOp,
    ) -> Result<PathAnswer, Error> {
        if self.let_on().as_deref() != let_on {
            return Err(denied(MODULE_MOVED));
        }
        request_built_for(&*self.inner, cx, built_for, path, op).await
    }

    /// What a call reaches now, as the gate notes what it let one run on.
    fn let_on(&self) -> Option<String> {
        if self.is_slot() {
            let_on(self.key.as_deref(), &self.inner.presence())
        } else {
            self.key.clone()
        }
    }

    /// What let the call `op` at `path` run; `None` for a call the gate leaves nothing for.
    ///
    /// # Errors
    ///
    /// The call was let run, but not on this device or not in `project` of `session`: it makes no request to the device, and one
    /// that acts on hardware leaves its act here.
    fn leave(
        &self,
        (process, reached): (&Process, Option<&str>),
        (session, project): (&Session, ProjectKey),
        cx: &CallContext,
        op: &PathOp,
        path: &str,
    ) -> Result<Option<Binding>, Error> {
        let carried = op.payload().map_or(&[][..], |(_, bytes)| bytes);
        // `inner` is the device of `key` for good, and `reached` adds what is loaded in a slot: what is compared here is what
        // the call reaches.
        let leave = locked(&process.bindings).take(&BindingKey::of(cx, op.access(), path), reached, carried);
        let (binding, why) = match leave {
            // each call and write to a slot has its leave, under its name in the API it was for: this one names another's item
            Leave::Unasked if self.is_slot() && matches!(op.innermost(), PathOp::Call(_) | PathOp::Write(_)) => {
                return Err(denied(MODULE_MOVED));
            }
            Leave::Unasked => return Ok(None),
            Leave::Given(binding) if binding.left(project) => (binding, PROJECT_CLOSED),
            Leave::Given(binding) => return Ok(Some(binding)),
            Leave::Other(binding) if self.is_slot() => (binding, MODULE_MOVED),
            Leave::Other(binding) => (binding, DEVICE_MOVED),
        };
        if binding.acting {
            session.record(binding.act(Some(&self.role), path, process.clock.now(), OutcomeOwned::Denied));
        }
        Err(denied(why))
    }
}

/// Whether the request was refused since the device has another API than the one it was built for: nothing went out.
fn is_changed(answer: &Result<PathAnswer, Error>) -> bool {
    answer.as_ref().is_err_and(DeviceChanged::is_in)
}

/// Tells the scripts that the caller of `cx` changed `path`: by a call, or by writing `written`.
fn changed(process: &Process, cx: &CallContext, path: &str, written: Option<&sw_script::Value>) {
    if let Ok(me) = process.actors.me(connection(cx)) {
        sw_scripts::acted(process, me.id, path, written);
    }
}

/// What `op` at `path` of `api` changes on a device: the value of a write, `Some(None)` for a call, `None` for the rest.
fn changed_by(op: &PathOp, api: Option<&ApiBundleOwned>, path: &[u32]) -> Option<Option<sw_script::Value>> {
    match op.innermost() {
        PathOp::Call(_) => Some(None),
        PathOp::Write(value) => sw_script::written_value(api?, path, value).map(Some),
        PathOp::Read | PathOp::Open(_) | PathOp::Resume(_) | PathOp::Sink(_) | PathOp::Observe(_) | PathOp::InMount { .. } => None,
    }
}

/// Writes the I2C call `call` of the device of `role`, with the argument bytes `args`, answered as `answer` over
/// `sent..answered`, on its bus's track; a call whose bytes are no call of its method is left off.
fn transcribe(
    session: &Session,
    (role, call): (&str, BusCall),
    args: &[u8],
    answer: &Result<PathAnswer, Error>,
    (sent, answered): (SessionTime, SessionTime),
) {
    let error;
    let answer = match answer {
        Ok(PathAnswer::Bytes(bytes)) => Answered::Bytes(bytes),
        Ok(PathAnswer::Stream { .. } | PathAnswer::Positioned { .. } | PathAnswer::Observed(_)) => return,
        Err(e) => {
            error = e.to_string();
            Answered::Failed(&error)
        }
    };
    let (start, end) = (Nanos::new(sent.raw()), Nanos::new(answered.raw()));
    let Some(item) = sw_i2c::transcribe(call.method, args, &answer, start, end) else {
        return;
    };
    let span = TimeRange::new(sent, answered.max(sent)).expect("a span that ends at or after its start");
    session.record_i2c(&item, (role, &call.bus), span);
}

/// Why the device refused the value of a write at `path` of its `api`, as a Rust expression ("PowerError::Latched");
/// `None` when it took the value or failed otherwise.
fn refusal(answer: &Result<PathAnswer, Error>, api: Option<&ApiBundleOwned>, path: &[u32]) -> Option<String> {
    let Ok(PathAnswer::Bytes(bytes)) = answer else { return None };
    let written = PathAnswer::Bytes(bytes.clone()).into_written().ok()?;
    if written == Written::Done {
        return None;
    }
    let named = api.and_then(|api| {
        let error = written.error(api, path).ok()??;
        to_expr(&error, write_error(api, path)?, api).ok()
    });
    Some(named.unwrap_or_else(|| "refused, for a reason the device's API does not name".to_owned()))
}

/// The outcome of a request answered with `answer`, whose value the device `refused` for that reason.
fn outcome(answer: &Result<PathAnswer, Error>, refused: Option<String>) -> OutcomeOwned {
    match (answer, refused) {
        (Ok(_), None) => OutcomeOwned::Ok,
        (Ok(_), Some(why)) => failed(&why),
        (Err(e), _) => failed(&DeviceChanged::words(e)),
    }
}

/// The outcome of a call the device answered with `error`.
fn failed(error: &str) -> OutcomeOwned {
    let text = clipped(error, REASON_MAX);
    OutcomeOwned::Failed {
        error: ww_api::prelude::MaxLen::new(text).expect("clipped to REASON_MAX"),
    }
}

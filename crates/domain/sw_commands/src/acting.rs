//! A mounted device seen through the process: a call the gate let act on hardware leaves its act on the Who track of
//! the caller's session, a call on an I2C bus its transaction on the bus's track there (I2C-2), and a UART port's
//! `configure` its line (UART-2). A setting written to a sound card tells that the sources changed: its format says
//! how many channels it records (TL-296).

use crate::gate::{Binding, BindingKey, Leave, device_path};
use crate::held::{DEVICE_MOVED, SESSION_MOVED};
use crate::lines::{configure_of, configured};
use crate::marks;
use crate::process::Process;
use crate::sources::sound_of;
use crate::state::Session;
use std::sync::{Arc, Weak};
use sw_actors::clipped;
use sw_api_types::{OutcomeOwned, REASON_MAX, SessionTime, TimeRange};
use sw_i2c::{Answered, BusCall};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, Written, write_error};
use wire_weaver::call::{BoxFuture, Error, ErrorKind, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;
use ww_self::expr::to_expr;
use ww_si::Nanos;

/// A device mounted under a role; requests go to `inner`.
struct Acting {
    inner: Arc<dyn MountBackend>,
    /// The process; a device outliving it forwards its requests without acts.
    process: Weak<Process>,
    role: String,
    /// The hub's key of the device; `None` for one not from the hub.
    key: Option<String>,
}

/// `backend`, the device of `key` when it came from the hub, as the process mounts it under `role`.
pub(crate) fn around(backend: Arc<dyn MountBackend>, process: &Arc<Process>, role: &str, key: Option<&str>) -> Arc<dyn MountBackend> {
    Arc::new(Acting {
        inner: backend,
        process: Arc::downgrade(process),
        role: role.to_owned(),
        key: key.map(str::to_owned),
    })
}

impl ByPath for Acting {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let Some(process) = self.process.upgrade() else {
            return self.inner.request(cx, path, op);
        };
        let session = process.session(cx);
        let api = self.inner.api();
        let text = device_path(&self.role, api.as_deref(), path);
        let binding = match self.leave(&process, &session, cx, &op, &text) {
            Ok(binding) => binding,
            Err(denied) => return Box::pin(core::future::ready(Err(denied))),
        };
        let line = configure_of(api.as_deref(), path);
        let writes = matches!(op, PathOp::Write(_));
        let sets_card = writes && sound_of(&process, &self.role).is_some();
        let changes = changed_by(&op, api.as_deref(), path);
        let i2c = api.as_deref().and_then(|api| sw_i2c::bus_call(api, path)).zip(match &op {
            PathOp::Call(args) => Some(args.clone()),
            _ => None,
        });
        Box::pin(async move {
            let sent = process.clock.now();
            let span = marks::device_call(&text);
            let answer = span
                .in_future_with(self.inner.request(cx, path, op), |span, answer| {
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
            if let Some((call, args)) = i2c {
                transcribe(&session, (&self.role, call), &args, &answer, (sent, answered));
            }
            let Some(binding) = binding else {
                return answer;
            };
            session.record(binding.act(Some(&self.role), &text, answered, outcome));
            answer
        })
    }
}

impl MountBackend for Acting {
    fn presence(&self) -> MountPresenceOwned {
        self.inner.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.inner.presence_changes()
    }
}

impl Acting {
    /// What let the call `op` at `path` run, for its act; `None` for a call that gets none.
    ///
    /// # Errors
    ///
    /// The call was let run, but not on this device or not in `session`: it makes no request to the device, and one
    /// that acts on hardware leaves its act here.
    fn leave(&self, process: &Process, session: &Session, cx: &CallContext, op: &PathOp, path: &str) -> Result<Option<Binding>, Error> {
        let carried = op.payload().map_or(&[][..], |(_, bytes)| bytes);
        // `inner` is the device of `key` for good: what is compared here is what the call reaches.
        let leave = locked(&process.bindings).take(&BindingKey::of(cx, op.access(), path), self.key.as_deref(), carried);
        let (binding, why) = match leave {
            Leave::Unasked => return Ok(None),
            Leave::Given(binding) if binding.left(session.id) => (binding, SESSION_MOVED),
            Leave::Given(binding) => return Ok(Some(binding).filter(|binding| binding.acting)),
            Leave::Other(binding) => (binding, DEVICE_MOVED),
        };
        if binding.acting {
            session.record(binding.act(Some(&self.role), path, process.clock.now(), OutcomeOwned::Denied));
        }
        Err(Error::new(ErrorKind::Denied, why.to_owned()))
    }
}

/// Tells the scripts that the caller of `cx` changed `path`: by a call, or by writing `written`.
fn changed(process: &Process, cx: &CallContext, path: &str, written: Option<&sw_script::Value>) {
    if let Ok(me) = process.actors.me(connection(cx)) {
        crate::scripts::acted(process, me.id, path, written);
    }
}

/// What `op` at `path` of `api` changes on a device: the value of a write, `Some(None)` for a call, `None` for the rest.
fn changed_by(op: &PathOp, api: Option<&ApiBundleOwned>, path: &[u32]) -> Option<Option<sw_script::Value>> {
    match op {
        PathOp::Call(_) => Some(None),
        PathOp::Write(value) => sw_script::written_value(api?, path, value).map(Some),
        PathOp::Read | PathOp::Open(_) | PathOp::Resume(_) | PathOp::Sink(_) | PathOp::Observe(_) => None,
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
        (Err(e), _) => failed(&e.to_string()),
    }
}

/// The outcome of a call the device answered with `error`.
fn failed(error: &str) -> OutcomeOwned {
    let text = clipped(error, REASON_MAX);
    OutcomeOwned::Failed {
        error: ww_api::prelude::MaxLen::new(text).expect("clipped to REASON_MAX"),
    }
}

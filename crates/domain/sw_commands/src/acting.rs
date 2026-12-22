//! A mounted device seen through the process: a call the gate let act on hardware leaves its act on the Who track of
//! the caller's session, a call on an I2C bus its transaction on the bus's track there (I2C-2), and a UART port's
//! `configure` its line (UART-2). A setting written to a sound card tells that the sources changed: its format says
//! how many channels it records (TL-296).

use crate::gate::{BindingKey, device_path};
use crate::lines::{configure_of, configured};
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use crate::sources::sound_of;
use crate::state::Session;
use std::sync::{Arc, Weak};
use sw_actors::clipped;
use sw_api_types::{OutcomeOwned, REASON_MAX, SessionTime, TimeRange};
use sw_i2c::{Answered, BusCall};
use sw_session_api::ChangeKind;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;
use ww_si::Nanos;

/// A device mounted under a role; requests go to `inner`.
struct Acting {
    inner: Arc<dyn MountBackend>,
    /// The process; a device outliving it forwards its requests without acts.
    process: Weak<Process>,
    role: String,
}

/// `backend` as the process mounts it under `role`.
pub(crate) fn around(backend: Arc<dyn MountBackend>, process: &Arc<Process>, role: &str) -> Arc<dyn MountBackend> {
    Arc::new(Acting {
        inner: backend,
        process: Arc::downgrade(process),
        role: role.to_owned(),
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
        let binding = locked(&process.bindings).take(&BindingKey::of(cx, &text));
        let line = configure_of(api.as_deref(), path);
        let sets_card = matches!(op, PathOp::Write(_)) && sound_of(&process, &self.role).is_some();
        let i2c = api.and_then(|api| sw_i2c::bus_call(&api, path)).zip(match &op {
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
            if sets_card && answer.is_ok() {
                process.note(ChangeKind::Sources);
            }
            if let Some((call, args)) = i2c {
                transcribe(&session, (&self.role, call), &args, &answer, (sent, answered));
            }
            let Some(binding) = binding else {
                return answer;
            };
            let outcome = match &answer {
                Ok(_) => OutcomeOwned::Ok,
                Err(e) => failed(e),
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

/// The outcome of a call the device answered with `error`.
fn failed(error: &Error) -> OutcomeOwned {
    let text = clipped(&error.to_string(), REASON_MAX);
    OutcomeOwned::Failed {
        error: ww_api::prelude::MaxLen::new(text).expect("clipped to REASON_MAX"),
    }
}

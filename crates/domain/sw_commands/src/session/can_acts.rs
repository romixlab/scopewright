//! The acts of `session.can` on the Who track (CAN-7): a frame on a real bus changes the world outside, as a call to
//! `devices.<role>` does. One sent once leaves one act. One on a timer leaves an act as it starts and one as it ends, none
//! for each frame.
//!
//! The gate leaves what let a command run, as it does for a call to a device; the command takes it out for its acts.

use super::Reply;
use crate::acting::failed;
use crate::process::Process;
use crate::state::Session;
use serde_json::json;
use std::sync::{Arc, Weak};
use sw_actors::ProjectKey;
use sw_api_types::{OutcomeOwned, SourceRefOwned};
use sw_calls::{Binding, BindingKey, Leave};
use sw_recording::can_timers::{OnOver, Over};
use sw_session_api::CanTimerOwned;
use sw_session_host::Clock;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;

/// Why the act of a timer whose device went says that it ended.
const DEVICE_LEFT: &str = "the device left";

/// What writes the acts of one call of `session.can`.
#[derive(Clone)]
pub(super) struct Acts {
    /// Weak, so that a timer keeps no session.
    session: Weak<Session>,
    project: ProjectKey,
    clock: Arc<dyn Clock>,
    path: &'static str,
    left: Binding,
}

impl Acts {
    /// For the call of `cx` to `path`; `None` where the gate left nothing for it or its project closed.
    pub(super) fn of(process: &Process, cx: &CallContext, path: &'static str) -> Option<Self> {
        let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
        let (Leave::Given(left) | Leave::Other(left)) = leave else {
            return None;
        };
        let (project, session) = process.fixed(cx).ok()?;
        Some(Self {
            session: Arc::downgrade(&session),
            project,
            clock: process.clock.clone(),
            path,
            left,
        })
    }

    /// Writes the act of the call, which sent on `bus` and is answered with `answer`.
    pub(super) fn answered<T>(&self, bus: &SourceRefOwned, answer: &Reply<T>) {
        let outcome = match answer {
            Ok(_) => OutcomeOwned::Ok,
            Err(error) => failed(&error.to_string()),
        };
        self.write(&self.left, bus, outcome);
    }

    /// Writes the act of the end of `timer`, now, with `outcome`.
    pub(super) fn ended(&self, timer: &CanTimerOwned, outcome: OutcomeOwned) {
        let args = json!({
            "timer": timer.id.0,
            "bus": { "role": timer.bus.role.0.as_str(), "path": timer.bus.path.as_str() },
            "sent": timer.sent.get(),
            "missed": timer.missed.get(),
        });
        let left = Binding {
            start: self.clock.now(),
            args: args.to_string(),
            ..self.left.clone()
        };
        self.write(&left, &timer.bus, outcome);
    }

    /// Writes the act that `left` let happen on `bus`, while the project it is of is open.
    fn write(&self, left: &Binding, bus: &SourceRefOwned, outcome: OutcomeOwned) {
        if let Some(session) = self.session.upgrade().filter(|session| session.key() == self.project) {
            session.record(left.act(Some(bus.role.0.as_str()), self.path, self.clock.now(), outcome));
        }
    }
}

/// Writes the act of a timer that ended by itself: that of who started it, as nobody else ended it.
pub(super) fn on_over(acts: Option<Acts>) -> OnOver {
    Box::new(move |timer, why| {
        let outcome = match why {
            Over::CallerLeft | Over::ProjectClosed => OutcomeOwned::Cancelled,
            Over::DeviceLeft => failed(DEVICE_LEFT),
            Over::Refused(why) => failed(why),
        };
        if let Some(acts) = acts {
            acts.ended(timer, outcome);
        }
    })
}

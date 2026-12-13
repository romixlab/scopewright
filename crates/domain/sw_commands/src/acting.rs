//! A mounted device seen through the session: a call the gate let act on hardware leaves its act on the Who track.

use crate::gate::{BindingKey, device_path};
use crate::lock::locked;
use crate::marks;
use crate::shared::Shared;
use std::sync::{Arc, Weak};
use sw_actors::clipped;
use sw_api_types::{OutcomeOwned, REASON_MAX};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// A device mounted under a role; requests go to `inner`.
struct Acting {
    inner: Arc<dyn MountBackend>,
    /// The session; a device outliving it forwards its requests without acts.
    shared: Weak<Shared>,
    role: String,
}

/// `backend` as the session mounts it under `role`.
pub(crate) fn around(backend: Arc<dyn MountBackend>, shared: &Arc<Shared>, role: &str) -> Arc<dyn MountBackend> {
    Arc::new(Acting {
        inner: backend,
        shared: Arc::downgrade(shared),
        role: role.to_owned(),
    })
}

impl ByPath for Acting {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let Some(shared) = self.shared.upgrade() else {
            return self.inner.request(cx, path, op);
        };
        let text = device_path(&self.role, self.inner.api().as_deref(), path);
        let binding = locked(&shared.bindings).take(&BindingKey::of(cx, &text));
        Box::pin(async move {
            let sent = shared.clock.now();
            let answer = self.inner.request(cx, path, op).await;
            let answered = shared.clock.now();
            marks::device_call(answer.as_ref().err(), answered - sent, &text);
            let Some(binding) = binding else {
                return answer;
            };
            let outcome = match &answer {
                Ok(_) => OutcomeOwned::Ok,
                Err(e) => failed(e),
            };
            shared.record(binding.act(Some(&self.role), &text, answered, outcome));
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

/// The outcome of a call the device answered with `error`.
fn failed(error: &Error) -> OutcomeOwned {
    let text = clipped(&error.to_string(), REASON_MAX);
    OutcomeOwned::Failed {
        error: ww_api::prelude::MaxLen::new(text).expect("clipped to REASON_MAX"),
    }
}

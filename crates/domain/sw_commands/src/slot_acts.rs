//! The act of a call that its slot of `devices` refused, as another device is there than the one it was let run on.
//!
//! The slot compares before the device hears of the call, so [crate::acting] writes nothing. What let the call run is then
//! still where the gate left it: it is taken out here for the act. A call the device heard of has none left and is not told
//! twice.

use crate::acting::is_changed;
use crate::gate::device_path;
use crate::process::Process;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::OutcomeOwned;
use sw_calls::BindingKey;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::{BuiltFor, MountBackend, MountCell, Serving};
use wire_weaver::ww_api::mount::{ApiTag, MountPresenceOwned};
use ww_self::ApiBundleOwned;

/// An entry of `devices` as one caller has it; requests go to its `cell`.
struct SlotActs {
    cell: Arc<MountCell>,
    /// Weak, so that a caller keeps no process.
    process: Weak<Process>,
    /// The entry's name, the role or `<role>.<slot>`, and the role; `None` where there is no such entry.
    names: Option<(String, String)>,
    /// The API the gate was asked about last.
    judged: Mutex<Option<Judged>>,
}

/// An API that was in the slot. It keeps no device: one that left may close.
#[derive(Clone)]
struct Judged {
    tag: Option<ApiTag>,
    api: Option<Arc<ApiBundleOwned>>,
}

/// A call on its way to the slot, as the gate knows it.
struct Sent {
    key: BindingKey,
    path: String,
    payload: Vec<u8>,
}

/// `cell`, the entry of `devices` at `at`, for a caller: a call it refuses for another device leaves its act.
pub(crate) fn around(process: &Arc<Process>, at: u32, cell: Arc<MountCell>) -> Arc<dyn MountBackend> {
    let role = process.devices.seat_of(at).map(|(role, _)| role);
    Arc::new(SlotActs {
        cell,
        process: Arc::downgrade(process),
        names: process.devices.role(at).zip(role),
        judged: Mutex::default(),
    })
}

impl SlotActs {
    /// The request `op` at `path` of the API with `tag`; `None` for a read, which leaves no act, and for a request of an API the
    /// gate was not asked about.
    fn sent(&self, cx: &CallContext, tag: Option<ApiTag>, path: &[u32], op: &PathOp) -> Option<Sent> {
        if !matches!(op.access(), Access::Call | Access::Write | Access::Stream) {
            return None;
        }
        let judged = locked(&self.judged).clone().filter(|judged| judged.tag == tag)?;
        let (name, _) = self.names.as_ref()?;
        let path = device_path(name, judged.api.as_deref(), path);
        Some(Sent {
            key: BindingKey::of(cx, op.access(), &path),
            path,
            payload: op.payload().map(|(_, bytes)| bytes.to_vec()).unwrap_or_default(),
        })
    }

    /// The `answer` to the request `sent`, whose act it leaves when the slot refused it.
    async fn answered(&self, sent: Option<Sent>, answer: BoxFuture<'_, Result<PathAnswer, Error>>) -> Result<PathAnswer, Error> {
        let answer = answer.await;
        if let Some(sent) = sent.filter(|_| is_changed(&answer)) {
            self.refused(&sent);
        }
        answer
    }

    /// Writes the act of `sent`, which did not run, in the project it was for; none where the device wrote it.
    fn refused(&self, sent: &Sent) {
        let Some(process) = self.process.upgrade() else { return };
        let left = locked(&process.bindings).take_exact(&sent.key, &sent.payload, &[]);
        let Some(binding) = left.filter(|binding| binding.acting) else {
            return;
        };
        if let Some(session) = binding.project.and_then(|key| process.project(key)) {
            let role = self.names.as_ref().map(|(_, role)| role.as_str());
            session.record(binding.act(role, &sent.path, process.clock.now(), OutcomeOwned::Denied));
        }
    }
}

impl ByPath for SlotActs {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.cell.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.cell.request(cx, path, op)
    }
}

impl MountBackend for SlotActs {
    fn presence(&self) -> MountPresenceOwned {
        self.cell.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.cell.presence_changes()
    }

    fn api_tag(&self) -> Option<ApiTag> {
        self.cell.api_tag()
    }

    /// A caller's view asks this before it asks the gate, about the same API.
    fn serving(&self) -> Serving {
        let serving = self.cell.serving();
        let judged = match &serving {
            Serving::Other(backend) => Some(Judged { tag: backend.api_tag(), api: backend.api() }),
            Serving::Itself | Serving::Nothing => None,
        };
        *locked(&self.judged) = judged;
        serving
    }

    fn request_for<'a>(
        &'a self,
        cx: &'a CallContext,
        built_for: BuiltFor,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let sent = self.sent(cx, built_for.tag(), path, &op);
        Box::pin(self.answered(sent, self.cell.request_for(cx, built_for, path, op)))
    }

    fn request_served_by<'a>(
        &'a self,
        cx: &'a CallContext,
        serving: &'a Serving,
        path: &'a [u32],
        op: PathOp,
    ) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let sent = self.sent(cx, None, path, &op);
        Box::pin(self.answered(sent, self.cell.request_served_by(cx, serving, path, op)))
    }
}

//! The session's sources: every stream a device under a role serves, as `session.sources` lists them and
//! `capture.record` opens them.

use crate::devices::Presences;
use crate::marks;
use crate::shared::Shared;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_channel::mpsc::Receiver;
use futures_lite::StreamExt as _;
use std::sync::{Arc, Weak};
use sw_actors::clipped;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_devices::{Blocked, DeviceStream, DeviceStreams, device_streams};
use sw_session_api::{ChangeKind, RecordBlock, SOURCE_NAME_MAX, SourceInfoOwned, SourceKind};
use wire_weaver::CallContext;
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;

/// A device under a role with its streams.
pub(crate) struct Streaming {
    pub(crate) role: String,
    pub(crate) device: Arc<MountCell>,
    pub(crate) api: Arc<ApiBundleOwned>,
    /// The hash of `api`; empty when the device tells none.
    pub(crate) hash: Vec<u8>,
    pub(crate) streams: Vec<DeviceStream>,
    /// The path of the method that tells the device's time.
    pub(crate) clock: Option<Vec<u32>>,
}

/// The devices under a role that tell their streams; one that does not is logged and left out, so it hides no other.
pub(crate) async fn streaming(shared: &Shared, cx: &CallContext) -> Vec<Streaming> {
    let mut all = Vec::new();
    for (role, device) in shared.devices.mounted() {
        let Some(hash) = api_hash(&device) else { continue };
        match device_streams(&*device, cx).await {
            Ok(DeviceStreams { api, streams, clock }) => all.push(Streaming { role, device, api, hash, streams, clock }),
            Err(e) => marks::no_streams(&role, &e),
        }
    }
    all
}

/// The name of the work of [follow].
const FOLLOWER: &str = "sw-sources";

/// Notes from now on when the sources are others, as the devices under the roles come and go. Once per session, and
/// nothing before its first device.
pub(crate) fn follow(shared: &Arc<Shared>) {
    let Some(arrivals) = shared.devices.arrivals() else { return };
    let work = noted(Arc::downgrade(shared), arrivals);
    if let Err(error) = shared.tasks.spawn(FOLLOWER, Box::pin(work)) {
        marks::sources_not_followed(&error);
    }
}

/// Notes each change of the sources until the session ends.
async fn noted(session: Weak<Shared>, mut arrivals: Receiver<Presences>) {
    let mut roles = Vec::new();
    while poll_fn(|cx| poll_moved(&mut arrivals, &mut roles, cx)).await.is_some() {
        let Some(shared) = session.upgrade() else { return };
        shared.note(ChangeKind::Sources);
    }
}

/// A role whose device is followed.
struct Followed {
    presences: Presences,
    /// The API that made its sources; `None` while it has none.
    hash: Option<Vec<u8>>,
}

/// Ready once a role has another API than before, `None` when the session ended.
fn poll_moved(arrivals: &mut Receiver<Presences>, roles: &mut Vec<Followed>, cx: &mut Context<'_>) -> Poll<Option<()>> {
    while let Poll::Ready(arrival) = arrivals.poll_next(cx) {
        let Some(presences) = arrival else { return Poll::Ready(None) };
        roles.push(Followed { presences, hash: None });
    }
    let mut moved = false;
    for role in roles {
        while let Poll::Ready(Some(presence)) = role.presences.poll_next(cx) {
            let hash = presence.ok().and_then(served);
            moved |= hash != role.hash;
            role.hash = hash;
        }
    }
    if moved { Poll::Ready(Some(())) } else { Poll::Pending }
}

/// The hash of the API `device` serves; `None` while nothing is there, or in a state of a later wire version.
fn api_hash(device: &MountCell) -> Option<Vec<u8>> {
    served(device.presence())
}

fn served(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    match presence {
        MountPresenceOwned::Up { hash, .. } => Some(hash.no_docs.hash),
        MountPresenceOwned::Absent | MountPresenceOwned::Unknown(_) => None,
    }
}

/// `stream` of the device under `role`, as `session.sources` lists it.
pub(crate) fn source_info(role: &str, stream: &DeviceStream) -> SourceInfoOwned {
    let name = clipped(&format!("{role} {}", stream.name), SOURCE_NAME_MAX);
    SourceInfoOwned {
        source: source_ref(role, stream),
        name: MaxLen::new(name).expect("clipped to SOURCE_NAME_MAX"),
        kind: if stream.series { SourceKind::Meter } else { SourceKind::Port },
        live: true,
        blocked: stream.blocked.map(block),
    }
}

/// The name of `stream` of the device under `role` on the wire.
pub(crate) fn source_ref(role: &str, stream: &DeviceStream) -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("a mounted role is valid")),
        path: MaxLen::new(stream.name.clone()).expect("sw_devices lists no path longer than SOURCE_PATH_MAX"),
    }
}

fn block(blocked: Blocked) -> RecordBlock {
    match blocked {
        Blocked::Positioned => RecordBlock::Positioned,
        Blocked::Batched => RecordBlock::Batched,
        Blocked::Arguments => RecordBlock::Arguments,
        Blocked::WireLine => RecordBlock::WireLine,
    }
}

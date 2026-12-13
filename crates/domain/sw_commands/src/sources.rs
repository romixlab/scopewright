//! The session's sources: every stream a device under a role serves, as `session.sources` lists them and
//! `capture.record` opens them.

use crate::{Shared, marks};
use std::sync::Arc;
use sw_actors::clipped;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_devices::{Blocked, DeviceStream, DeviceStreams, device_streams};
use sw_session_api::{RecordBlock, SOURCE_NAME_MAX, SourceInfoOwned, SourceKind};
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

/// The hash of the API `device` serves; `None` while nothing is there, or in a state of a later wire version.
fn api_hash(device: &MountCell) -> Option<Vec<u8>> {
    match device.presence() {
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

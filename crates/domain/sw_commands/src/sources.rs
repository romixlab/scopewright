//! The session's sources: every stream a device under a role serves, as `session.sources` lists them and
//! `capture.record` opens them.

use crate::{Shared, marks};
use sw_actors::clipped;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_devices::{Blocked, DeviceStream, device_streams};
use sw_session_api::{RecordBlock, SOURCE_NAME_MAX, SourceInfoOwned, SourceKind};
use wire_weaver::CallContext;
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;

/// A device under a role with its streams.
pub(crate) struct Streaming {
    pub(crate) role: String,
    pub(crate) streams: Vec<DeviceStream>,
}

/// The devices under a role that tell their streams; one that does not is logged and left out, so it hides no other.
pub(crate) async fn streaming(shared: &Shared, cx: &CallContext) -> Vec<Streaming> {
    let mut all = Vec::new();
    for (role, device) in shared.devices.mounted() {
        if !is_up(&device) {
            continue;
        }
        match device_streams(&*device, cx).await {
            Ok(found) => all.push(Streaming { role, streams: found.streams }),
            Err(e) => marks::no_streams(&role, &e),
        }
    }
    all
}

fn is_up(device: &MountCell) -> bool {
    matches!(device.presence(), MountPresenceOwned::Up { .. })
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

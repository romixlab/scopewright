//! The devices under the roles as they come and go: each change of the API one serves is a change of the sources.

use crate::host::RecordHost;
use crate::marks;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_channel::mpsc::Receiver;
use futures_lite::StreamExt as _;
use std::sync::{Arc, Weak};
use sw_session_api::ChangeKind;
use sw_session_host::mounts::Presences;
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;

/// The name of the work of [follow].
const FOLLOWER: &str = "sw-sources";

/// Notes from now on when the sources are others, as the devices under the roles come and go. Once per process, and
/// nothing before its first device.
pub fn follow<H: RecordHost>(process: &Arc<H>) {
    let Some(arrivals) = process.devices().arrivals() else { return };
    let work = noted(Arc::downgrade(process), arrivals);
    if let Err(error) = process.tasks().spawn(FOLLOWER, Box::pin(work)) {
        marks::sources_not_followed(&error);
    }
}

/// Notes each change of the sources until the session ends.
async fn noted<H: RecordHost>(process: Weak<H>, mut arrivals: Receiver<Presences>) {
    let mut roles = Vec::new();
    while poll_fn(|cx| poll_moved(&mut arrivals, &mut roles, cx)).await.is_some() {
        let Some(live) = process.upgrade() else { return };
        live.note(ChangeKind::Sources);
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
pub(crate) fn api_hash(device: &MountCell) -> Option<Vec<u8>> {
    served(device.presence())
}

fn served(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    match presence {
        MountPresenceOwned::Up { hash, .. } => Some(hash.no_docs.hash),
        MountPresenceOwned::Absent | MountPresenceOwned::Unknown(_) => None,
    }
}

//! A port that lists devices of its own beside another port's: what it keeps to tell its followers both.

use crate::port::{Follower, HubPort, Listing};
use std::sync::{Arc, Mutex};

/// The state of a port that wraps another, with the devices it adds.
pub(crate) trait Beside: Send + Sync + 'static {
    /// The other port.
    fn inner(&self) -> &Arc<dyn HubPort>;

    /// The followers, and what the other port told last.
    fn heard(&self) -> &Heard;

    /// `listing` of the other port with the devices of this one, sorted by key.
    fn merged(&self, listing: Listing) -> Listing;
}

/// The followers of a port that wraps another, and what the other one told last.
#[derive(Default)]
pub(crate) struct Heard(Mutex<Told>);

/// What [Heard] holds.
#[derive(Default)]
struct Told {
    followers: Vec<Follower>,
    /// The other port's last listing; `None` while it cannot be read or before it told one.
    last: Option<Listing>,
    /// Whether the other port was asked to follow.
    following: bool,
}

/// Gives every listing of `port` to `follower`; the first one makes it follow the other port.
pub(crate) fn follow<P: Beside>(port: &Arc<P>, follower: Follower) {
    let first = {
        let mut told = crate::lock::locked(&port.heard().0);
        told.followers.push(follower);
        !core::mem::replace(&mut told.following, true)
    };
    if !first {
        return tell(port.as_ref());
    }
    let port_of = Arc::downgrade(port);
    port.inner().follow(Arc::new(move |listing| {
        let Some(port) = port_of.upgrade() else { return };
        crate::lock::locked(&port.heard().0).last = listing.cloned();
        tell(port.as_ref());
    }));
}

/// Gives the merged listing to every follower of `port`, its state free for what a follower asks back.
pub(crate) fn tell<P: Beside>(port: &P) {
    let (last, followers) = {
        let told = crate::lock::locked(&port.heard().0);
        (told.last.clone(), told.followers.clone())
    };
    let merged = last.map(|listing| port.merged(listing));
    for follower in followers {
        follower(merged.as_ref());
    }
}

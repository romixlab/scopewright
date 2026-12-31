//! A port that lists devices of its own beside another port's, as the sound cards and the serial ports are: what it keeps to
//! tell its followers both.

use crate::port::{Follower, HubPort, Listing};
use std::sync::{Arc, Mutex};

/// The state of a port that wraps another, with the devices it adds.
pub trait Beside: Send + Sync + 'static {
    /// The other port.
    fn inner(&self) -> &Arc<dyn HubPort>;

    /// The followers, and what the other port told last.
    fn heard(&self) -> &Heard;

    /// `listing` of the other port with the devices of this one, sorted by key.
    fn merged(&self, listing: Listing) -> Listing;
}

/// The followers of a port that wraps another, and what the other one told last.
#[derive(Default)]
pub struct Heard(Mutex<Told>);

/// What [Heard] holds.
#[derive(Default)]
struct Told {
    followers: Vec<Follower>,
    /// The other port's last listing; `None` while it cannot be read or before it told one.
    last: Option<Listing>,
    /// Whether the other port was asked to follow.
    following: bool,
    telling: Telling,
}

/// Whether a thread gives the listing to the followers.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Telling {
    #[default]
    Nobody,
    /// One does, with the newest state.
    Newest,
    /// One does, and the state changed since it took it: it tells once more.
    Behind,
}

/// The one thread's turn to tell. A follower that panics ends it too, so that the next change is told.
struct Turn<'a> {
    heard: &'a Heard,
    ended: bool,
}

impl<'a> Turn<'a> {
    /// The turn of this thread, unless another one tells: that one then tells the change too.
    fn take(heard: &'a Heard) -> Option<Self> {
        let mut told = crate::lock::locked(&heard.0);
        if told.telling != Telling::Nobody {
            told.telling = Telling::Behind;
            return None;
        }
        told.telling = Telling::Newest;
        Some(Self { heard, ended: false })
    }

    /// What the other port told last, and whom to tell.
    fn state(&self) -> (Option<Listing>, Vec<Follower>) {
        let mut told = crate::lock::locked(&self.heard.0);
        told.telling = Telling::Newest;
        (told.last.clone(), told.followers.clone())
    }

    /// Ends the turn, unless the state changed since [Self::state].
    fn end(&mut self) -> bool {
        let mut told = crate::lock::locked(&self.heard.0);
        if told.telling == Telling::Newest {
            told.telling = Telling::Nobody;
            self.ended = true;
        }
        self.ended
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if !self.ended {
            crate::lock::locked(&self.heard.0).telling = Telling::Nobody;
        }
    }
}

/// Gives every listing of `port` to `follower`; the first one makes it follow the other port.
pub fn follow<P: Beside>(port: &Arc<P>, follower: Follower) {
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
///
/// One thread tells at a time, so that the listing a follower hears last is the newest. While another one tells, this
/// returns at once and that one tells once more.
pub fn tell<P: Beside>(port: &P) {
    let Some(mut turn) = Turn::take(port.heard()) else { return };
    loop {
        let (last, followers) = turn.state();
        let merged = last.map(|listing| port.merged(listing));
        for follower in followers {
            follower(merged.as_ref());
        }
        if turn.end() {
            return;
        }
    }
}

/// What ends a name clipped to its field of the device list.
const CLIP_MARK: &str = "…";

/// `text` in a field of the device list of `N` bytes: the system names a device as it likes, so a longer name ends in
/// "…" at a whole letter.
#[must_use]
pub fn clipped<const N: usize>(text: &str) -> String {
    if text.len() <= N {
        return text.to_owned();
    }
    let mut end = N - CLIP_MARK.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CLIP_MARK}", &text[..end])
}

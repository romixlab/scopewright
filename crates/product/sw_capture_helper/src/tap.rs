//! What packets are read from.

use crate::pcapng::Packets;
use std::io;
use std::os::fd::BorrowedFd;
use std::time::Duration;
use sw_os_traffic::Link;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most packets a source gives in one turn where each is copied by itself, so that none keeps the others waiting.
pub(crate) const TURN_MAX: usize = 64;

/// An open source.
///
/// A card is read through a ring shared with the kernel, or by a plain socket. A USB bus has its own device.
pub(crate) trait Tap {
    /// What to wait on.
    fn fd(&self) -> BorrowedFd<'_>;

    /// What the capture says of it.
    fn about(&self) -> About;

    /// Puts what there is, at most [`TURN_MAX`] packets or a block of a ring, on `packets`. It never waits.
    ///
    /// # Errors
    ///
    /// The source went away, or the system can't read it.
    fn read(&mut self, packets: &mut Packets<'_>) -> io::Result<Turn>;

    /// The capture is over: where it can, [`Self::read`] gives what came before this call and nothing later.
    fn stop(&mut self) {}

    /// Whether packets came that [`Self::read`] can't give yet. [`Self::fd`] tells when it can.
    fn has_more(&self) -> bool {
        false
    }

    /// How long to wait at most before the next read, where [`Self::fd`] does not tell of everything.
    fn wait_max(&self) -> Option<Duration> {
        None
    }

    /// The packets lost after the last one read, once it is over; `None` where the kernel does not say.
    fn lost_after(&self) -> Option<Count<Item, u64>>;
}

/// What a turn came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    /// There may be more.
    More,
    /// There was nothing.
    Empty,
}

/// A source as the capture tells of it.
#[derive(Debug, Clone)]
pub(crate) struct About {
    pub(crate) name: String,
    pub(crate) link: Link,
    pub(crate) snap: Bytes<u32>,
    /// How its times and losses are to be read, a sentence each.
    pub(crate) notes: String,
}

/// The packets of a source so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Counts {
    pub(crate) read: Count<Item, u64>,
    /// Those the kernel dropped as the buffer was full; `None` where it does not say.
    pub(crate) lost: Option<Count<Item, u64>>,
}

impl Counts {
    /// Counts one more packet, and those `lost` before it.
    pub(crate) fn add(&mut self, lost: Option<Count<Item, u64>>) {
        self.read = Count::new(self.read.get().saturating_add(1));
        self.lose(lost);
    }

    /// Counts those `lost`.
    pub(crate) fn lose(&mut self, lost: Option<Count<Item, u64>>) {
        if let Some(lost) = lost {
            self.lost = Some(Count::new(self.lost.map_or(0, Count::get).saturating_add(lost.get())));
        }
    }
}

//! Extended messages longer than a frame: their parts, put together.

use alloc::vec::Vec;
use sw_items::pd::{PdDirection, PdKind, PdPacket, PdSender};
use ww_si::Bytes;

/// Whose parts belong together: those one way, for one receiver, from one sender. The device hears both sides of a
/// talk with the cable, so the first two do not tell them apart.
pub(crate) type Way = (PdDirection, Option<PdPacket>, PdSender);

/// What a part made of its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step<'a> {
    /// The message is whole: its data.
    Whole(&'a [u8]),
    /// More parts follow.
    More,
    /// A part before this one was not heard.
    Missing,
}

/// The messages in the making, at most one each [Way].
#[derive(Debug, Default)]
pub(crate) struct Parts(Vec<Long>);

/// An extended message in the making; kept when whole, for a part that is repeated.
#[derive(Debug)]
struct Long {
    way: Way,
    kind: PdKind,
    size: Bytes<u16>,
    /// The part that comes next, from 0.
    next: u8,
    data: Vec<u8>,
}

impl Parts {
    /// Forgets every message in the making.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes `part` with `data`, of a message of `kind` that is `size` bytes long.
    pub(crate) fn take(&mut self, way: Way, kind: PdKind, size: Bytes<u16>, (part, data): (u8, &[u8])) -> Step<'_> {
        if part == 0 {
            self.0.retain(|long| long.way != way);
            self.0.push(Long { way, kind, size, next: 0, data: Vec::new() });
        }
        let Some(long) = self.0.iter_mut().find(|long| long.way == way && long.kind == kind && long.size == size) else {
            return Step::Missing;
        };
        if part == long.next {
            long.data.extend_from_slice(data);
            long.next += 1;
        } else if part + 1 != long.next {
            return Step::Missing;
        }
        if long.data.len() == usize::from(size.get()) {
            Step::Whole(&long.data)
        } else {
            Step::More
        }
    }
}

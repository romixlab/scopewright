//! The room a film of recorded time takes: its size is known long before its last frame, so the person is asked early.

use sw_video::{FREE_MIN, Room};
use ww_si::units::Frame;
use ww_si::{Bytes, Count};

/// The frames that tell how large a film gets, at least, and the share of them all.
const KNOWN_FRAMES_MIN: Count<Frame, u32> = Count::new(30);
/// One frame of so many, which is 5 %.
const KNOWN_SHARE: u32 = 20;

/// The bytes still to come of a film of `frames`, the first `written` of which take `bytes`; `None` until enough are
/// written to tell.
pub(super) fn coming(bytes: Bytes<u64>, written: Count<Frame, u32>, frames: Count<Frame, u32>) -> Option<Bytes<u64>> {
    let known = KNOWN_FRAMES_MIN.get().max(frames.get().div_ceil(KNOWN_SHARE));
    if written.get() < known {
        return None;
    }
    let left = u128::from(frames.get().saturating_sub(written.get()));
    let coming = u128::from(bytes.get()) * left / u128::from(written.get());
    Some(Bytes::new(u64::try_from(coming).unwrap_or(u64::MAX)))
}

/// Watches the disk for one film: the person is asked once.
#[derive(Debug, Clone, Copy)]
pub(super) struct RoomLeft {
    keep: Bytes<u64>,
    is_asked: bool,
}

impl RoomLeft {
    /// Of a film that is to leave `keep` free, the setting `data.keep_free`.
    pub(super) fn new(keep: Bytes<u64>) -> Self {
        Self { keep, is_asked: false }
    }

    /// What to do with `free` bytes left while so many are still `coming`. A disk that does not say counts as one with
    /// room.
    pub(super) fn look(&mut self, free: Option<Bytes<u64>>, coming: Option<Bytes<u64>>) -> Room {
        let Some(free) = free else { return Room::Enough };
        if free <= FREE_MIN {
            return Room::Full;
        }
        let coming = coming.map_or(0, Bytes::get);
        if self.is_asked || free.get().saturating_sub(coming) >= self.keep.get() {
            return Room::Enough;
        }
        self.is_asked = true;
        Room::Ask
    }
}

#[cfg(test)]
mod tests {
    use super::{RoomLeft, coming};
    use sw_video::{FREE_MIN, Room};
    use ww_si::{Bytes, Count};

    #[test]
    fn the_size_is_known_after_a_twentieth_of_the_frames_and_thirty_at_least() {
        let of = |written, frames| coming(Bytes::new(1_000), Count::new(written), Count::new(frames)).map(Bytes::get);
        assert_eq!(of(29, 60), None);
        assert_eq!(of(30, 60), Some(1_000));
        assert_eq!(of(119, 2_400), None);
        assert_eq!(of(120, 2_400), Some(19_000));
        assert_eq!(of(60, 60), Some(0), "nothing after the last");
    }

    #[test]
    fn the_person_is_asked_once_before_the_room_is_gone() {
        let gib = |n: u64| Bytes::new(n << 30);
        let mut room = RoomLeft::new(gib(10));
        assert_eq!(room.look(Some(gib(20)), None), Room::Enough);
        assert_eq!(room.look(Some(gib(20)), Some(gib(10))), Room::Enough);
        assert_eq!(room.look(Some(gib(20)), Some(gib(11))), Room::Ask, "it would leave 9");
        assert_eq!(room.look(Some(gib(20)), Some(gib(11))), Room::Enough, "asked already");
        assert_eq!(room.look(Some(FREE_MIN), None), Room::Full);
        assert_eq!(RoomLeft::new(gib(10)).look(Some(gib(9)), None), Room::Ask, "at the start too");
        assert_eq!(RoomLeft::new(gib(10)).look(None, None), Room::Enough, "a disk that does not say");
    }
}

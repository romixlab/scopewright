//! The packets of a stream, put together from the segments of its pages.

use crate::page::Page;
use core::mem::take;

/// The longest packet kept: a longer one, such as tags with a picture, is cut here.
const PACKET_LEN_MAX: usize = 1 << 20;

/// Puts the packets of one stream together.
#[derive(Debug, Default)]
pub(crate) struct Packets {
    /// The beginning of a packet that goes on on the next page.
    open: Option<Vec<u8>>,
    /// The number the next page has.
    next: Option<u32>,
}

/// The packets that end on a page.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    /// Them, in order.
    pub(crate) packets: Vec<Vec<u8>>,
    /// Whether some are missing before them.
    pub(crate) is_broken: bool,
}

/// How a page goes on from the one before it.
struct Joint {
    /// The beginning of the packet the page goes on with.
    before: Option<Vec<u8>>,
    /// The page goes on with a packet whose beginning is missing.
    is_headless: bool,
    /// Whether packets are missing before those of the page.
    is_broken: bool,
}

impl Packets {
    /// Joins `page` to the pages taken before.
    fn join(&mut self, page: &Page) -> Joint {
        let has_gap = self.next.is_some_and(|next| next != page.sequence);
        self.next = Some(page.sequence.wrapping_add(1));
        let before = self.open.take();
        let was_open = before.is_some();
        let before = before.filter(|_| page.is_continued() && !has_gap);
        let is_headless = page.is_continued() && before.is_none();
        let is_broken = has_gap || is_headless || (was_open && before.is_none());
        Joint { before, is_headless, is_broken }
    }

    /// Takes the next page of the stream.
    pub(crate) fn take(&mut self, page: &Page) -> Taken {
        let Joint { before, mut is_headless, is_broken } = self.join(page);
        let mut is_open = before.is_some();
        let mut packet = before.unwrap_or_default();
        let mut packets = Vec::new();
        let mut body = page.body.as_slice();
        for lace in &page.laces {
            let (segment, rest) = body.split_at_checked(usize::from(*lace)).unwrap_or((body, &[]));
            body = rest;
            is_open = *lace == u8::MAX;
            if !is_headless {
                let room = PACKET_LEN_MAX.saturating_sub(packet.len());
                packet.extend(segment.iter().take(room));
            }
            if !is_open && !take(&mut is_headless) {
                packets.push(take(&mut packet));
            }
        }
        if is_open && !is_headless {
            self.open = Some(packet);
        }
        Taken { packets, is_broken }
    }
}

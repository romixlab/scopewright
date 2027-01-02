//! The packets of a file in the order of their times.

use crate::packet::Packet;
use crate::{COMMENT_MAX, PcapError, Reader, Step};
use core::ops::Range;
use std::borrow::Cow;
use std::collections::BTreeMap;
use sw_net_items::{FRAME_BYTES_MAX, Frame, FrameNumber};
use ww_api::prelude::{MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Most packets held back to be put in the order of their times. A capture of several interfaces mixes them within a few.
const HELD_MAX: usize = 65_536;
/// Most bytes of them.
const HELD_BYTES_MAX: usize = 16 << 20;
/// Bytes of the file that are asked for at once.
const PART: u64 = 256 << 10;
/// Most bytes of a frame's item beside its texts and those of the packet.
const ITEM_HEAD_MAX: usize = 64;

/// A packet whose turn it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Due {
    /// Where it stands: never before the one that came last.
    pub(crate) at: Nanos<i64>,
    /// It as an item of the frames track.
    pub(crate) item: Vec<u8>,
}

/// The packets read so far of which the file has more than their items keep.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Cut {
    /// Those longer than an item keeps.
    pub(crate) frames: Count<Item, u64>,
    /// Those with a longer comment.
    pub(crate) comments: Count<Item, u64>,
}

impl Cut {
    /// Counts `packet` where its item keeps less of it.
    fn count(&mut self, packet: &Packet<'_>) {
        let one_more = |count: &mut Count<Item, u64>, is_cut: bool| *count = Count::new(count.get().saturating_add(is_cut.into()));
        one_more(&mut self.frames, packet.data.len() > FRAME_BYTES_MAX);
        one_more(&mut self.comments, packet.comment.as_ref().is_some_and(|comment| comment.is_cut));
    }
}

/// Reads the packets of a file and gives them in the order of their times.
///
/// Whoever has the file brings the bytes that [Self::lacks] names, until it lacks none, then takes one packet.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    reader: Reader,
    size: Bytes<u64>,
    /// Bytes of the file it was given.
    given: Bytes<u64>,
    held: BTreeMap<(Nanos<i64>, FrameNumber), Vec<u8>>,
    /// The first packets of the file while none of them has a time: they stand at the first one that has.
    untimed: Vec<(FrameNumber, Vec<u8>)>,
    /// Bytes of `held` and `untimed`.
    held_bytes: usize,
    /// Packets read so far.
    count: Count<Item, u64>,
    /// The time of the packet read last, for one that has none; `None` before the first with a time.
    before: Option<Nanos<i64>>,
    /// Where the packet given last stands.
    last: Option<Nanos<i64>>,
    late: Count<Item, u64>,
    cut: Cut,
    error: Option<PcapError>,
    is_over: bool,
}

impl Queue {
    /// The packets of a file of `size`.
    pub(crate) fn new(size: Bytes<u64>) -> Self {
        Self { size, ..Self::default() }
    }

    /// The bytes of the file it needs before the next packet is due; none once [Self::take] may be called.
    pub(crate) fn lacks(&mut self) -> Option<Range<u64>> {
        while !self.is_over && self.held.len() + self.untimed.len() < HELD_MAX && self.held_bytes < HELD_BYTES_MAX {
            match self.reader.step() {
                Ok(Step::Packet(packet)) => {
                    self.count = Count::new(self.count.get().saturating_add(1));
                    let Ok(number) = FrameNumber::try_new(self.count.get()) else {
                        continue;
                    };
                    self.cut.count(&packet);
                    let (time, item) = (packet.time, item(number, &packet));
                    self.hold((time, number), item);
                }
                Ok(Step::Hungry) if self.given < self.size => {
                    let from = self.given.get();
                    return Some(from..self.size.get().min(from.saturating_add(PART)));
                }
                Ok(Step::Hungry) => self.reader.end(),
                Ok(Step::End) => self.is_over = true,
                Err(error) => {
                    self.error = Some(error);
                    self.is_over = true;
                }
            }
        }
        if self.held.is_empty() {
            // no packet of the file has a time, or none as far as it may be held
            self.time_untimed(Nanos::new(0));
        }
        None
    }

    /// Holds the packet `item`, the file's `number`, which came at `time` where the file says it.
    fn hold(&mut self, (time, number): (Option<Nanos<i64>>, FrameNumber), item: Vec<u8>) {
        self.held_bytes += item.len();
        let Some(at) = time.or(self.before) else {
            self.untimed.push((number, item));
            return;
        };
        self.time_untimed(at);
        self.held.insert((at, number), item);
    }

    /// Puts the packets before the first one with a time at `at`, and those without a time after it.
    fn time_untimed(&mut self, at: Nanos<i64>) {
        self.before = Some(at);
        for (number, item) in self.untimed.drain(..) {
            self.held.insert((at, number), item);
        }
    }

    /// Takes the bytes that [Self::lacks] named.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.given = Bytes::new(self.given.get().saturating_add(bytes.len() as u64));
        self.reader.feed(bytes);
    }

    /// When the next packet stands; `None` after the last.
    pub(crate) fn next_at(&self) -> Option<Nanos<i64>> {
        self.held.first_key_value().map(|((at, _), _)| *at)
    }

    /// The next packet; `None` after the last.
    pub(crate) fn take(&mut self) -> Option<Due> {
        let ((at, _), item) = self.held.pop_first()?;
        self.held_bytes -= item.len();
        let last = self.last.unwrap_or(at);
        if at < last {
            self.late = Count::new(self.late.get().saturating_add(1));
        }
        let at = at.max(last);
        self.last = Some(at);
        Some(Due { at, item })
    }

    /// The packets that stand later than their time, as they lie too far behind others in the file.
    pub(crate) fn late(&self) -> Count<Item, u64> {
        self.late
    }

    /// The packets of which the file has more than their items keep.
    pub(crate) fn cut(&self) -> Cut {
        self.cut
    }

    /// Why the file did not read to its end, once it did not.
    pub(crate) fn error(&self) -> Option<PcapError> {
        self.error
    }

    /// The reader, for what it knows of the file.
    pub(crate) fn reader(&self) -> &Reader {
        &self.reader
    }

    /// How much of the file it read, and the file's size.
    pub(crate) fn read(&self) -> (Bytes<u64>, Bytes<u64>) {
        (self.reader.position(), self.size)
    }
}

/// `packet`, the file's `number`, as an item of the frames track.
pub(crate) fn item(number: FrameNumber, packet: &Packet<'_>) -> Vec<u8> {
    let data = packet.data.get(..FRAME_BYTES_MAX).unwrap_or(packet.data);
    let comment = comment(packet);
    let (name, comment) = (packet.interface_name, comment.as_deref());
    let texts = name.map_or(0, str::len) + comment.map_or(0, str::len);
    let frame = Frame {
        number,
        link: packet.link,
        interface: packet.interface,
        timed: packet.time.is_some(),
        length: packet.length,
        data: MaxLen::new(RefVec::new_bytes(data)).expect("cut to FRAME_BYTES_MAX"),
        interface_name: name.map(|name| MaxLen::new(name).expect("the reader cuts it to NAME_MAX")),
        comment: comment.map(|comment| MaxLen::new(comment).expect("the reader cuts it to COMMENT_MAX")),
    };
    let mut buffer = vec![0; data.len() + texts + ITEM_HEAD_MAX];
    let written = frame.to_ww_bytes(&mut buffer).expect("a frame takes few bytes beside its data and texts").len();
    buffer.truncate(written);
    buffer
}

/// The comment of `packet`, with the packets lost before it on a line in front: a gap in the capture shows where it is.
fn comment<'p>(packet: &'p Packet<'_>) -> Option<Cow<'p, str>> {
    let own = packet.comment.as_ref().map(|comment| comment.kept.as_str());
    let Some(lost) = packet.lost.map(Count::get).filter(|lost| *lost > 0) else {
        return own.map(Cow::Borrowed);
    };
    let packets = if lost == 1 { "packet" } else { "packets" };
    let mut text = format!("The capture lost {lost} {packets} before this one.");
    if let Some(own) = own {
        text.push('\n');
        text.push_str(own);
        text.truncate(text.floor_char_boundary(COMMENT_MAX));
    }
    Some(Cow::Owned(text))
}

#[cfg(test)]
mod tests {
    use super::{HELD_MAX, Queue};
    use sw_net_items::FrameOwned;
    use ww_api::prelude::DeserializeShrinkWrapOwned as _;
    use ww_si::Bytes;

    /// A pcap with a packet of one byte at each of `seconds`.
    fn file(seconds: impl Iterator<Item = u32>) -> Vec<u8> {
        let mut file: Vec<u8> = [0xa1b2_c3d4_u32, 0x0002_0004, 0, 0, 65_535, 1].iter().flat_map(|word| word.to_be_bytes()).collect();
        for second in seconds {
            file.extend([second, 0, 1, 1].iter().flat_map(|word: &u32| word.to_be_bytes()));
            file.push(0);
        }
        file
    }

    /// The second each packet stands at and its number, and how many stand late.
    fn read(file: &[u8]) -> (Vec<(i64, u64)>, u64) {
        let mut queue = Queue::new(Bytes::new(file.len() as u64));
        let mut read = Vec::new();
        loop {
            while let Some(part) = queue.lacks() {
                queue.feed(file.get(part.start as usize..part.end as usize).expect("within the file"));
            }
            let Some(due) = queue.take() else { break };
            let frame = FrameOwned::from_ww_bytes_owned(&due.item).expect("a frame");
            read.push((due.at.get() / 1_000_000_000, frame.number.get()));
        }
        assert_eq!(queue.error(), None);
        (read, queue.late().get())
    }

    #[test]
    fn packets_out_of_order_stand_at_their_times_and_keep_their_numbers() {
        assert_eq!(read(&file([5, 3, 4, 3].into_iter())), (vec![(3, 2), (3, 4), (4, 3), (5, 1)], 0));
    }

    /// A pcapng with a packet of one byte at each of `seconds`, a simple one where there is none.
    fn file_ng(seconds: &[Option<u32>]) -> Vec<u8> {
        let mut blocks: Vec<Vec<u32>> = vec![
            vec![0x0a0d_0d0a, 28, 0x1a2b_3c4d, 0x0001_0000, u32::MAX, u32::MAX, 28],
            // steps of 1 s: option 9 of one byte, 0
            vec![1, 28, 0x0001_0000, 0, 0x0009_0001, 0, 28],
        ];
        blocks.extend(seconds.iter().map(|second| match second {
            Some(second) => vec![6, 36, 0, 0, *second, 1, 1, 0, 36],
            None => vec![3, 20, 1, 0, 20],
        }));
        blocks.iter().flatten().flat_map(|word| word.to_be_bytes()).collect()
    }

    #[test]
    fn packets_without_a_time_stand_at_the_one_before_and_the_first_ones_at_the_first_time() {
        let file = file_ng(&[None, None, Some(7), None, Some(9), None]);
        assert_eq!(read(&file), (vec![(7, 1), (7, 2), (7, 3), (7, 4), (9, 5), (9, 6)], 0));
        assert_eq!(read(&file_ng(&[None, None])), (vec![(0, 1), (0, 2)], 0), "no packet has a time");
    }

    #[test]
    fn packets_without_a_time_are_held_only_as_far_as_others() {
        let mut seconds = vec![None; HELD_MAX + 1];
        seconds.push(Some(7));
        let (read, late) = read(&file_ng(&seconds));
        assert_eq!((read.len(), late), (HELD_MAX + 2, 0));
        assert_eq!(read.last(), Some(&(7, HELD_MAX as u64 + 2)));
        assert!(read.iter().rev().skip(1).all(|(at, _)| *at == 0), "they do not wait for the first time for ever");
    }

    #[test]
    fn a_packet_far_behind_stands_late_and_is_counted() {
        let many = u32::try_from(HELD_MAX).expect("fits") + 10;
        let (read, late) = read(&file((100..100 + many).chain([50])));
        assert_eq!(late, 1);
        assert_eq!(read.len(), HELD_MAX + 11);
        assert!(read.is_sorted_by_key(|(at, _)| *at), "in order");
        assert!(read.contains(&(110, u64::from(many) + 1)), "right after the packets given before it was read");
    }
}

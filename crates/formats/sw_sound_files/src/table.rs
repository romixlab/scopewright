//! The packets of a file that lists them: where each is, and how many samples it holds.

use crate::head::Damage;
use crate::input::Input;
use crate::packet::{Next, PACKET_MAX, PacketSource, Place};
use exact_units::units::{Item, Sample};
use exact_units::{Bytes, Count, Index};
use std::io;

/// Most packets of a file: 27 hours of AAC at 44.1 kHz.
pub(crate) const PACKETS_MAX: Count<Item, u32> = Count::new(1 << 22);
/// Most bytes of a table of them that are read: 4 for each of [PACKETS_MAX].
pub(crate) const TABLE_MAX: Bytes<u32> = Bytes::new(4 << 22);

/// A packet of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) at: Bytes<u64>,
    /// None for one that is not of this sound.
    pub(crate) len: Bytes<u32>,
    pub(crate) samples: Count<Sample, u32>,
}

/// The packets of a file, in the order of their sound.
#[derive(Debug, Default)]
pub(crate) struct Table {
    packets: Vec<Listed>,
    /// The packet read next.
    next: Index<Item, u32>,
    /// Its first sample.
    first: Index<Sample, u64>,
}

impl Table {
    /// The table of `packets`.
    pub(crate) fn new(packets: Vec<Listed>) -> Self {
        Self { packets, next: Index::new(0), first: Index::new(0) }
    }

    /// The samples of every packet.
    pub(crate) fn samples(&self) -> Count<Sample, u64> {
        Count::new(self.packets.iter().map(|packet| u64::from(packet.samples.get())).sum())
    }

    /// Whether a packet ends past a file of `len`.
    pub(crate) fn is_past(&self, len: Bytes<u64>) -> bool {
        self.packets
            .iter()
            .any(|packet| packet.at.get().saturating_add(u64::from(packet.len.get())) > len.get())
    }
}

impl PacketSource for Table {
    fn about(&self, _: Bytes<u64>) -> Option<Count<Sample, u64>> {
        Some(self.samples())
    }

    fn rewind(&mut self) {
        self.next = Index::new(0);
        self.first = Index::new(0);
    }

    // to the packet before the one that holds the sample: a decoder of AAC needs it
    fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        let (mut index, mut first, mut before) = (0, 0u64, (0, 0));
        for packet in &self.packets {
            let end = first.saturating_add(u64::from(packet.samples.get()));
            if end > to.get() {
                break;
            }
            before = (index, first);
            index += 1;
            first = end;
        }
        self.next = Index::new(before.0);
        self.first = Index::new(before.1);
        true
    }

    // one that is too long, or not of this sound, is passed and counted; one the file ends in ends the sound
    fn next(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next> {
        let Some(packet) = self.packets.get(self.next.get() as usize).copied() else {
            return Ok(Next::End);
        };
        let len = packet.len.get();
        let is_read = (1..=PACKET_MAX.get()).contains(&len);
        if is_read {
            input.read_once(packet.at, Bytes::new(len), bytes)?;
        }
        let place = Place { first: self.first, samples: packet.samples };
        self.next += Count::new(1);
        self.first = Index::new(self.first.get().saturating_add(u64::from(packet.samples.get())));
        if !is_read {
            damage.lose();
            return Ok(Next::Passed);
        }
        if bytes.len() < len as usize {
            damage.is_cut = true;
            self.next = Index::new(self.packets.len() as u32);
            return Ok(Next::End);
        }
        Ok(Next::Packet(place))
    }
}

#[cfg(test)]
mod tests {
    use super::{Listed, Table};
    use crate::head::Damage;
    use crate::input::Input;
    use crate::packet::{Next, PacketSource as _, Place};
    use exact_units::{Bytes, Count, Index};
    use std::io::Cursor;

    fn packet(at: u64, len: u32) -> Listed {
        Listed {
            at: Bytes::new(at),
            len: Bytes::new(len),
            samples: Count::new(10),
        }
    }

    #[test]
    fn packets_come_in_order_and_a_cut_ends_them() {
        let mut input = Input::new(Box::new(Cursor::new(vec![7; 10]))).expect("opens");
        let mut table = Table::new(vec![packet(5, 3), packet(0, 0), packet(0, 2), packet(8, 4), packet(0, 1)]);
        assert!(table.is_past(input.len()));
        let (mut damage, mut bytes) = (Damage::default(), Vec::new());
        let place = |first| Next::Packet(Place { first: Index::new(first), samples: Count::new(10) });
        for (expected, len) in [(place(0), 3), (Next::Passed, 3), (place(20), 2), (Next::End, 2), (Next::End, 2)] {
            assert_eq!(table.next(&mut input, &mut damage, &mut bytes).expect("reads"), expected);
            assert_eq!(bytes.len(), len);
        }
        assert_eq!((damage.losses, damage.is_cut), (Count::new(1), true));
        table.seek(Index::new(29));
        assert_eq!(table.next(&mut input, &mut damage, &mut bytes).expect("reads"), Next::Passed, "the one before");
    }
}

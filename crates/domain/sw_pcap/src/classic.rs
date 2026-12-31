//! The older format, pcap: a header of 24 bytes, then packets, each behind a header of 16 bytes.

use crate::packet::{FileClock, Interface, on_the_wire};
use crate::source::{Order, Source, Stop, Values};
use crate::{BLOCK_MAX, Packet, PcapError};
use sw_items::net::LinkType;
use ww_si::Bytes;

/// Bytes of the file's header.
const FILE_HEADER: usize = 24;
/// Bytes of the header of a packet.
const PACKET_HEADER: usize = 16;

/// What the file's first four bytes say: the byte order and the steps of its times in a second; `None` for no pcap.
fn magic(first: [u8; 4]) -> Option<(Order, u32)> {
    [Order::Big, Order::Little].into_iter().find_map(|order| match order.u32(first) {
        0xa1b2_c3d4 => Some((order, 1_000_000)),
        0xa1b2_3c4d => Some((order, 1_000_000_000)),
        _ => None,
    })
}

/// The packets of a pcap file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Classic {
    order: Order,
    link: LinkType,
    /// The steps of its times in a second.
    steps_per_second: u32,
    clock: FileClock,
}

impl Classic {
    /// Reads the file's header, whose first four bytes are `first`, and its one interface.
    pub(crate) fn begin(source: &mut Source, first: [u8; 4]) -> Result<(Self, Interface), Stop> {
        let at = source.begin()?;
        let (order, steps_per_second) = magic(first).ok_or(PcapError::NotACapture)?;
        let mut values = Values { left: source.front(FILE_HEADER, at)?, order };
        // the magic, the versions and two reserved fields, which old writers filled and a reader must not heed
        values.bytes(16);
        let (snap, network) = values.u32().zip(values.u32()).ok_or(PcapError::Cut { at })?;
        source.pass(Bytes::new(FILE_HEADER as u64), at);
        // the upper half tells of the frame check sequence
        let link = LinkType((network & 0xffff) as u16);
        let clock = FileClock { steps_per_second: steps_per_second.into(), ..FileClock::MICROS };
        let interface = Interface {
            link,
            name: None,
            snap: (snap != 0).then_some(Bytes::new(snap)),
            clock,
        };
        Ok((Self { order, link, steps_per_second, clock }, interface))
    }

    /// The next packet.
    pub(crate) fn next<'s>(&self, source: &'s mut Source) -> Result<Packet<'s>, Stop> {
        let at = source.begin()?;
        let mut values = Values { left: source.front(PACKET_HEADER, at)?, order: self.order };
        let mut next = || values.u32().ok_or(PcapError::Cut { at });
        let (seconds, fraction, kept, length) = (next()?, next()?, next()?, next()?);
        let length = on_the_wire(length, kept);
        let kept = kept as usize;
        if kept > BLOCK_MAX {
            return Err(PcapError::TooLong { at }.into());
        }
        let whole = PACKET_HEADER + kept;
        source.front(whole, at)?;
        source.pass(Bytes::new(whole as u64), at);
        let steps = u64::from(seconds) * u64::from(self.steps_per_second) + u64::from(fraction);
        Ok(Packet {
            link: self.link,
            interface: 0,
            time: self.clock.time(steps),
            length,
            data: source.behind(kept, 0),
        })
    }
}

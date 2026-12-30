//! The newer format, pcapng: blocks, each of a type and a length, in sections with a byte order and interfaces of their
//! own (draft-ietf-opsawg-pcapng).

use crate::packet::{FileClock, Interface};
use crate::source::{Order, Source, Stop, Values};
use crate::{BLOCK_MAX, INTERFACES_MAX, NAME_MAX, Packet, PcapError};
use sw_items::net::LinkType;
use ww_si::{Bytes, Secs};

/// The type of the block a section begins with, the same in either byte order.
pub(crate) const SECTION: [u8; 4] = [0x0a, 0x0d, 0x0d, 0x0a];
/// The type of a block that tells of an interface.
const INTERFACE: u32 = 1;
/// The type of a packet's block of the first drafts.
const OLD_PACKET: u32 = 2;
/// The type of a block that is a packet without a time.
const SIMPLE_PACKET: u32 = 3;
/// The type of a packet's block.
const PACKET: u32 = 6;
/// Bytes of a block beside its body: its type, and its length before and after.
const FRAME: u32 = 12;

/// Options of an interface's block.
const OPTION_NAME: u16 = 2;
const OPTION_RESOLUTION: u16 = 9;
const OPTION_OFFSET: u16 = 14;

/// The blocks of a pcapng file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ng {
    /// The byte order of the section.
    order: Order,
    /// How many interfaces the sections before this one have.
    before: usize,
}

/// Where the bytes of a packet lie in its block's body, and what the block says of it.
struct Found {
    link: LinkType,
    interface: u32,
    time: Option<ww_si::Nanos<i64>>,
    length: Bytes<u32>,
    /// Bytes of the body before the packet's.
    from: usize,
    /// Bytes the file keeps of it.
    kept: usize,
}

/// A packet's block as its first bytes say it, by either type.
struct Head {
    interface: u32,
    steps: u64,
    kept: u32,
    length: u32,
}

impl Ng {
    /// Reads the first section's block.
    pub(crate) fn begin(source: &mut Source) -> Result<Self, Stop> {
        let at = source.begin()?;
        let mut reader = Self { order: Order::Little, before: 0 };
        reader.section(source, (at, 0))?;
        Ok(reader)
    }

    /// The next packet. The interfaces told before it join `interfaces`.
    pub(crate) fn next<'s>(&mut self, source: &'s mut Source, interfaces: &mut Vec<Interface>) -> Result<Packet<'s>, Stop> {
        let (Found { link, interface, time, length, from, kept }, body) = loop {
            let at = source.begin()?;
            if source.front(SECTION.len(), at)? == SECTION {
                self.section(source, (at, interfaces.len()))?;
            } else if let Some(found) = self.block(source, at, interfaces)? {
                break found;
            }
        };
        // the bytes of a packet lie between the first ones of its body and the second length of its block
        let data = source.behind(body - from, 4).get(..kept).unwrap_or_default();
        Ok(Packet { link, interface, time, length, data })
    }

    /// Reads a section's block, which begins at `at`; the file has `before` interfaces so far.
    fn section(&mut self, source: &mut Source, (at, before): (Bytes<u64>, usize)) -> Result<(), Stop> {
        let head = source.front(12, at)?;
        let order = match head.get(8..).unwrap_or_default() {
            [0x1a, 0x2b, 0x3c, 0x4d] => Order::Big,
            [0x4d, 0x3c, 0x2b, 0x1a] => Order::Little,
            _ => return Err(PcapError::Damaged { at, why: "a section in no byte order" }.into()),
        };
        let total = Values { left: head.get(4..).unwrap_or_default(), order }.u32().ok_or(PcapError::Cut { at })?;
        // the byte order, the version and the section's length are always there
        if body_of(total, at)? < 16 {
            return Err(PcapError::Damaged { at, why: "a section shorter than its header" }.into());
        }
        source.pass(Bytes::new(total.into()), at);
        (self.order, self.before) = (order, before);
        Ok(())
    }

    /// Reads the block that begins at `at`: a packet and the length of the block's body, or none for any other block.
    fn block(&self, source: &mut Source, at: Bytes<u64>, interfaces: &mut Vec<Interface>) -> Result<Option<(Found, usize)>, Stop> {
        let mut head = Values { left: source.front(8, at)?, order: self.order };
        let (kind, total) = head.u32().zip(head.u32()).ok_or(PcapError::Cut { at })?;
        let body = body_of(total, at)? as usize;
        let whole = Bytes::new(u64::from(total));
        if !matches!(kind, INTERFACE | OLD_PACKET | SIMPLE_PACKET | PACKET) {
            source.pass(whole, at);
            return Ok(None);
        }
        if body > BLOCK_MAX {
            return Err(PcapError::TooLong { at }.into());
        }
        let mut block = Values {
            left: source.front(body + FRAME as usize, at)?,
            order: self.order,
        };
        block.bytes(8);
        let values = Values { left: block.bytes(body).unwrap_or_default(), order: self.order };
        if block.u32() != Some(total) {
            return Err(PcapError::Damaged { at, why: "its two lengths differ" }.into());
        }
        let found = if kind == INTERFACE {
            if interfaces.len() >= INTERFACES_MAX {
                return Err(PcapError::TooManyInterfaces.into());
            }
            interfaces.push(interface(values).ok_or(PcapError::Damaged { at, why: "an interface that does not read" })?);
            None
        } else {
            let of_section = interfaces.get(self.before..).unwrap_or_default();
            let found = if kind == SIMPLE_PACKET {
                self.simple(values, of_section)
            } else {
                self.packet(values, (kind, of_section))
            };
            Some((found.map_err(|why| PcapError::Damaged { at, why })?, body))
        };
        source.pass(whole, at);
        Ok(found)
    }

    /// The packet of a block with a time.
    fn packet(&self, mut values: Values<'_>, (kind, interfaces): (u32, &[Interface])) -> Result<Found, &'static str> {
        let head = head(&mut values, kind).ok_or("a packet shorter than its header")?;
        let of = interfaces.get(head.interface as usize).ok_or("a packet of an interface it does not tell of")?;
        let kept = head.kept as usize;
        values.bytes(kept).ok_or("a packet longer than its block")?;
        Ok(Found {
            link: of.link,
            interface: self.in_file(head.interface),
            time: of.clock.time(head.steps),
            length: Bytes::new(head.length),
            from: 20,
            kept,
        })
    }

    /// The packet of a block without a time, of the section's first interface.
    fn simple(&self, mut values: Values<'_>, interfaces: &[Interface]) -> Result<Found, &'static str> {
        let of = interfaces.first().ok_or("a packet before any interface")?;
        let length = values.u32().ok_or("a packet shorter than its header")?;
        let kept = of.snap.map_or(length, |snap| length.min(snap.get())) as usize;
        values.bytes(kept).ok_or("a packet longer than its block")?;
        Ok(Found {
            link: of.link,
            interface: self.in_file(0),
            time: None,
            length: Bytes::new(length),
            from: 4,
            kept,
        })
    }

    /// The place in the file of interface `of_section` of the section.
    fn in_file(&self, of_section: u32) -> u32 {
        // at most INTERFACES_MAX before it
        of_section.saturating_add(u32::try_from(self.before).unwrap_or(u32::MAX))
    }
}

/// Bytes of the body of a block at `at` that says it is `total` long.
fn body_of(total: u32, at: Bytes<u64>) -> Result<u32, PcapError> {
    let body = total.checked_sub(FRAME).filter(|body| body.is_multiple_of(4));
    body.ok_or(PcapError::Damaged { at, why: "a length no block has" })
}

/// The first 20 bytes of a packet's block of type `kind`.
fn head(values: &mut Values<'_>, kind: u32) -> Option<Head> {
    let interface = if kind == OLD_PACKET {
        let interface = values.u16()?;
        // the packets dropped before it
        values.u16()?;
        u32::from(interface)
    } else {
        values.u32()?
    };
    let (high, low) = (values.u32()?, values.u32()?);
    let steps = u64::from(high) << 32 | u64::from(low);
    Some(Head { interface, steps, kept: values.u32()?, length: values.u32()? })
}

/// The interface of a block; `None` for a block too short for one, or whose times are finer than any clock.
fn interface(mut values: Values<'_>) -> Option<Interface> {
    let link = LinkType(values.u16()?);
    values.u16()?;
    let snap = values.u32()?;
    let mut name = None;
    let mut clock = FileClock::MICROS;
    // the options end with one of type 0, or with the block
    while let Some((kind, len)) = values.u16().zip(values.u16()).filter(|(kind, _)| *kind != 0) {
        let len = usize::from(len);
        let value = values.bytes(len)?;
        values.bytes(len.next_multiple_of(4) - len)?;
        match (kind, value) {
            (OPTION_NAME, text) => name = Some(cut(&String::from_utf8_lossy(text)).to_owned()),
            (OPTION_RESOLUTION, [resolution, ..]) => {
                clock = FileClock { offset: clock.offset, ..FileClock::of_resolution(*resolution)? };
            }
            (OPTION_OFFSET, _) => {
                let mut offset = Values { left: value, order: values.order };
                clock.offset = Secs::new(offset.u64()?.cast_signed());
            }
            _ => {}
        }
    }
    Some(Interface { link, name, snap: (snap != 0).then_some(Bytes::new(snap)), clock })
}

/// `name` cut to [NAME_MAX] bytes.
fn cut(name: &str) -> &str {
    name.get(..name.floor_char_boundary(NAME_MAX)).unwrap_or(name)
}

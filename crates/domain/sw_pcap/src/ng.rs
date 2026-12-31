//! The newer format, pcapng: blocks, each of a type and a length, in sections with a byte order and interfaces of their
//! own (draft-ietf-opsawg-pcapng).

use crate::packet::{FileClock, Interface, on_the_wire};
use crate::source::{Order, Source, Stop, Values};
use crate::{BLOCK_MAX, COMMENT_MAX, INTERFACES_MAX, NAME_MAX, Packet, PcapError, Text};
use sw_net_items::LinkType;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Secs};

/// The type of the block a section begins with, the same in either byte order.
pub(crate) const SECTION: [u8; 4] = [0x0a, 0x0d, 0x0d, 0x0a];
/// The type of a block that tells of an interface.
const INTERFACE: u32 = 1;
/// The type of a packet's block of the first drafts.
const OLD_PACKET: u32 = 2;
/// The type of a block that is a packet without a time.
const SIMPLE_PACKET: u32 = 3;
/// The type of a block that counts the packets of an interface.
const STATISTICS: u32 = 5;
/// The type of a packet's block.
const PACKET: u32 = 6;
/// Bytes of a section's block up to its length: its type, its length, the byte order and the version.
const SECTION_HEAD: usize = 16;
/// Bytes of a block beside its body: its type, and its length before and after.
const FRAME: u32 = 12;

/// The option of any block that is a comment.
const OPTION_COMMENT: u16 = 1;
/// Options of an interface's block.
const OPTION_NAME: u16 = 2;
const OPTION_DESCRIPTION: u16 = 3;
const OPTION_RESOLUTION: u16 = 9;
const OPTION_OFFSET: u16 = 14;
/// The option of a packet's block that counts the packets lost before it.
const OPTION_LOST: u16 = 4;
/// Options of an interface's statistics: the packets it dropped, and those the system dropped.
const OPTION_DROPPED: u16 = 5;
const OPTION_DROPPED_BY_SYSTEM: u16 = 7;

/// The blocks of a pcapng file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ng {
    /// The byte order of the section.
    order: Order,
    /// How many interfaces the sections before this one have.
    before: usize,
    /// Whether the section is of a version whose blocks are known; else all of them are passed over.
    is_known: bool,
    /// The sections passed over.
    unknown: Count<Item, u64>,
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
    /// Options may follow its bytes.
    has_options: bool,
    /// Packets lost before it, where the head of its block says it.
    lost: Option<Count<Item, u64>>,
}

/// A packet's block as its first bytes say it, by either type.
struct Head {
    interface: u32,
    steps: u64,
    kept: u32,
    length: u32,
    lost: Option<Count<Item, u64>>,
}

impl Ng {
    /// Reads the first section's block.
    pub(crate) fn begin(source: &mut Source) -> Result<Self, Stop> {
        let at = source.begin()?;
        let mut reader = Self {
            order: Order::Little,
            before: 0,
            is_known: false,
            unknown: Count::new(0),
        };
        reader.section(source, (at, 0))?;
        Ok(reader)
    }

    /// The sections of a version that is not known, whose packets are not read.
    pub(crate) fn unknown(&self) -> Count<Item, u64> {
        self.unknown
    }

    /// The next packet. The interfaces told before it join `interfaces`.
    pub(crate) fn next<'s>(&mut self, source: &'s mut Source, interfaces: &'s mut Vec<Interface>) -> Result<Packet<'s>, Stop> {
        let (found, body) = loop {
            let at = source.begin()?;
            if source.front(SECTION.len(), at)? == SECTION {
                self.section(source, (at, interfaces.len()))?;
            } else if let Some(found) = self.block(source, at, interfaces)? {
                break found;
            }
        };
        // the bytes of a packet lie between the first ones of its body and the second length of its block
        let Found { link, interface, time, length, from, kept, has_options, lost } = found;
        let block = source.behind(body - from, 4);
        let options = block.get(kept.next_multiple_of(4)..).filter(|_| has_options).unwrap_or_default();
        let (comment, told) = said(Values { left: options, order: self.order });
        let lost = told.or(lost);
        if let Some((of, lost)) = interfaces.get_mut(interface as usize).zip(lost) {
            of.lost = plus(of.lost, lost);
        }
        let of = interfaces.get(interface as usize);
        Ok(Packet {
            link,
            interface,
            time,
            length,
            data: block.get(..kept).unwrap_or_default(),
            interface_name: of.and_then(|of| of.name.as_ref()).map(|name| name.kept.as_str()),
            comment,
            lost,
        })
    }

    /// Reads a section's block, which begins at `at`; the file has `before` interfaces so far.
    fn section(&mut self, source: &mut Source, (at, before): (Bytes<u64>, usize)) -> Result<(), Stop> {
        let head = source.front(SECTION_HEAD, at)?;
        let order = match head.get(8..12).unwrap_or_default() {
            [0x1a, 0x2b, 0x3c, 0x4d] => Order::Big,
            [0x4d, 0x3c, 0x2b, 0x1a] => Order::Little,
            _ => return Err(PcapError::Damaged { at, why: "a section in no byte order" }.into()),
        };
        let mut values = Values { left: head.get(4..).unwrap_or_default(), order };
        let total = values.u32().ok_or(PcapError::Cut { at })?;
        // the byte order, the version and the section's length are always there
        if body_of(total, at)? < 16 {
            return Err(PcapError::Damaged { at, why: "a section shorter than its header" }.into());
        }
        values.u32();
        let version = values.u16().zip(values.u16());
        // 1.2 is what some writers call 1.0, and any other changed what a block or a section is
        self.is_known = matches!(version, Some((1, 0 | 2)));
        if !self.is_known {
            self.unknown = Count::new(self.unknown.get().saturating_add(1));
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
        if !self.is_known || !matches!(kind, INTERFACE | OLD_PACKET | SIMPLE_PACKET | STATISTICS | PACKET) {
            source.pass(whole, at);
            return Ok(None);
        }
        if body > BLOCK_MAX {
            return Err(PcapError::TooLong { at }.into());
        }
        let values = self.body(source.front(body + FRAME as usize, at)?, body);
        let values = values.ok_or(PcapError::Damaged { at, why: "its two lengths differ" })?;
        let found = self.told(kind, values, at, interfaces)?;
        source.pass(whole, at);
        Ok(found.map(|found| (found, body)))
    }

    /// What the block of type `kind` at `at` with the body `values` tells: a packet, or an interface, which joins `interfaces`.
    fn told(&self, kind: u32, values: Values<'_>, at: Bytes<u64>, interfaces: &mut Vec<Interface>) -> Result<Option<Found>, PcapError> {
        if kind == INTERFACE {
            join(interfaces, values, at)?;
            return Ok(None);
        }
        if kind == STATISTICS {
            count(interfaces.get_mut(self.before..).unwrap_or_default(), values);
            return Ok(None);
        }
        let of_section = interfaces.get(self.before..).unwrap_or_default();
        let found = self.packet(values, (kind, of_section)).map_err(|why| PcapError::Damaged { at, why })?;
        Ok(Some(found))
    }

    /// The body of `block`, which is `body` long; `None` where the length behind it is not the one before it.
    fn body<'b>(&self, block: &'b [u8], body: usize) -> Option<Values<'b>> {
        let mut block = Values { left: block, order: self.order };
        block.u32()?;
        let total = block.u32()?;
        let values = Values { left: block.bytes(body)?, order: self.order };
        (block.u32()? == total).then_some(values)
    }

    /// The packet of a block of type `kind`.
    fn packet(&self, values: Values<'_>, (kind, interfaces): (u32, &[Interface])) -> Result<Found, &'static str> {
        if kind == SIMPLE_PACKET {
            self.simple(values, interfaces)
        } else {
            self.timed(values, (kind, interfaces))
        }
    }

    /// The packet of a block with a time.
    fn timed(&self, mut values: Values<'_>, (kind, interfaces): (u32, &[Interface])) -> Result<Found, &'static str> {
        let head = head(&mut values, kind).ok_or("a packet shorter than its header")?;
        let of = interfaces.get(head.interface as usize).ok_or("a packet of an interface it does not tell of")?;
        let kept = head.kept as usize;
        values.bytes(kept).ok_or("a packet longer than its block")?;
        Ok(Found {
            link: of.link,
            interface: self.in_file(head.interface),
            time: of.clock.time(head.steps),
            length: on_the_wire(head.length, head.kept),
            from: 20,
            kept,
            has_options: true,
            lost: head.lost,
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
            has_options: false,
            lost: None,
        })
    }

    /// The place in the file of interface `of_section` of the section.
    fn in_file(&self, of_section: u32) -> u32 {
        // at most INTERFACES_MAX before it
        of_section.saturating_add(u32::try_from(self.before).unwrap_or(u32::MAX))
    }
}

/// Adds the interface of the block at `at` with the body `values` to `interfaces`.
fn join(interfaces: &mut Vec<Interface>, values: Values<'_>, at: Bytes<u64>) -> Result<(), PcapError> {
    if interfaces.len() >= INTERFACES_MAX {
        return Err(PcapError::TooManyInterfaces);
    }
    interfaces.push(interface(values).ok_or(PcapError::Damaged { at, why: "an interface that does not read" })?);
    Ok(())
}

/// Bytes of the body of a block at `at` that says it is `total` long.
fn body_of(total: u32, at: Bytes<u64>) -> Result<u32, PcapError> {
    let body = total.checked_sub(FRAME).filter(|body| body.is_multiple_of(4));
    body.ok_or(PcapError::Damaged { at, why: "a length no block has" })
}

/// The first 20 bytes of a packet's block of type `kind`.
fn head(values: &mut Values<'_>, kind: u32) -> Option<Head> {
    let (interface, lost) = if kind == OLD_PACKET {
        let (interface, lost) = (values.u16()?, values.u16()?);
        // the greatest number says that nobody counted
        (u32::from(interface), (lost != u16::MAX).then(|| Count::new(lost.into())))
    } else {
        (values.u32()?, None)
    };
    let (high, low) = (values.u32()?, values.u32()?);
    let steps = u64::from(high) << 32 | u64::from(low);
    Some(Head {
        interface,
        steps,
        kept: values.u32()?,
        length: values.u32()?,
        lost,
    })
}

/// The interface of a block; `None` for a block too short for one, or an option longer than the block.
fn interface(mut values: Values<'_>) -> Option<Interface> {
    let link = LinkType(values.u16()?);
    values.u16()?;
    let mut interface = Interface::new(link, Bytes::new(values.u32()?), FileClock::MICROS);
    while let Some((kind, value)) = option(&mut values).ok()? {
        interface.option(kind, value)?;
    }
    Some(interface)
}

/// The next option of a block, its type and its value: none after the last, which one of type 0 or the block ends. One
/// longer than the block is an error.
fn option<'b>(values: &mut Values<'b>) -> Result<Option<(u16, Values<'b>)>, &'static str> {
    let Some((kind, len)) = values.u16().zip(values.u16()).filter(|(kind, _)| *kind != 0) else {
        return Ok(None);
    };
    let too_long = "an option longer than its block";
    let len = usize::from(len);
    let value = Values { left: values.bytes(len).ok_or(too_long)?, order: values.order };
    values.bytes(len.next_multiple_of(4) - len).ok_or(too_long)?;
    Ok(Some((kind, value)))
}

/// What the `options` of a packet say: its comments, and the packets lost before it. One that does not read ends them: the
/// packet before it is whole.
fn said(mut options: Values<'_>) -> (Option<Text>, Option<Count<Item, u64>>) {
    let (mut comment, mut lost) = (None, None);
    while let Ok(Some((kind, mut value))) = option(&mut options) {
        match kind {
            OPTION_COMMENT => Text::add::<COMMENT_MAX>(&mut comment, value.left),
            OPTION_LOST => lost = value.u64().map(Count::new),
            _ => {}
        }
    }
    (comment, lost)
}

/// Takes in the statistics `values` of one of the section's `interfaces`: they count all packets lost since the capture began,
/// so also those that packets told of. Statistics that do not read are passed over, as every packet stands without them.
fn count(interfaces: &mut [Interface], mut values: Values<'_>) {
    let of = values.u32().and_then(|interface| interfaces.get_mut(interface as usize));
    let Some(of) = of.filter(|_| values.u64().is_some()) else {
        return;
    };
    let mut lost = Count::new(0);
    while let Ok(Some((kind, mut value))) = option(&mut values) {
        if let (OPTION_DROPPED | OPTION_DROPPED_BY_SYSTEM, Some(dropped)) = (kind, value.u64()) {
            lost = plus(lost, Count::new(dropped));
        }
    }
    of.lost = of.lost.max(lost);
}

/// Both counts together. A damaged file may say any number.
fn plus(one: Count<Item, u64>, other: Count<Item, u64>) -> Count<Item, u64> {
    Count::new(one.get().saturating_add(other.get()))
}

impl Interface {
    /// Takes in the option of type `kind`; `None` for one that does not read.
    fn option(&mut self, kind: u16, mut value: Values<'_>) -> Option<()> {
        match (kind, value.left) {
            (OPTION_COMMENT, text) => Text::add::<COMMENT_MAX>(&mut self.comment, text),
            (OPTION_NAME, text) => self.name = Text::read::<NAME_MAX>(text),
            (OPTION_DESCRIPTION, text) => self.description = Text::read::<COMMENT_MAX>(text),
            (OPTION_RESOLUTION, [resolution, ..]) => {
                self.clock = FileClock {
                    offset: self.clock.offset,
                    ..FileClock::of_resolution(*resolution)
                };
            }
            (OPTION_OFFSET, _) => self.clock.offset = Secs::new(value.u64()?.cast_signed()),
            _ => {}
        }
        Some(())
    }
}

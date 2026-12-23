//! A frame: its header, and the header of an extended message.

use sw_items::pd::{PD_DATA_MAX, PdClass, PdDataRole, PdHeader, PdKind, PdPacket, PdPowerRole, PdRevision, PdSender, PdTrouble};
use ww_si::Bytes;

/// Bytes of the header, and of the extended header after it.
const HEADER_LEN: usize = 2;
/// Bytes of one object.
const OBJECT_LEN: usize = 4;
/// Most bytes of data in one part of an extended message.
const PART_MAX: usize = 26;

/// A frame with its header read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame<'a> {
    /// The table its type is of.
    pub(crate) class: PdClass,
    /// Its type.
    pub(crate) kind: PdKind,
    /// Its header.
    pub(crate) header: PdHeader,
    /// How many objects the header says follow.
    objects: usize,
    /// What follows the header.
    pub(crate) rest: &'a [u8],
}

/// The part of an extended message in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    /// Data of the message.
    Data {
        /// Which part, from 0.
        part: u8,
        /// How long the whole message is, at most [PD_DATA_MAX].
        size: Bytes<u16>,
        /// The data in this part.
        data: &'a [u8],
    },
    /// Asks for a part.
    Asked {
        /// Which part, from 0.
        part: u8,
    },
}

impl<'a> Frame<'a> {
    /// `bytes` as a frame for `packet`; none when they are too short for a header.
    pub(crate) fn read(packet: Option<PdPacket>, bytes: &'a [u8]) -> Option<Self> {
        let (head, rest) = bytes.split_first_chunk::<HEADER_LEN>()?;
        let head = u16::from_le_bytes(*head);
        let objects = usize::from(head >> 12 & 0b111);
        let class = match (head >> 15, objects) {
            (1, _) => PdClass::Extended,
            (_, 0) => PdClass::Control,
            _ => PdClass::Data,
        };
        let revision = match head >> 6 & 0b11 {
            0 => PdRevision::R1,
            1 => PdRevision::R2,
            2 => PdRevision::R3,
            _ => PdRevision::Reserved,
        };
        Some(Self {
            class,
            kind: PdKind::of(class, (head & 0b1_1111) as u8),
            header: PdHeader {
                revision,
                number: (head >> 9 & 0b111) as u8,
                sender: sender(packet, head),
            },
            objects,
            rest,
        })
    }

    /// The first thing wrong with a frame's header or length; `None` for a good one. The length of an extended message
    /// is checked with its [part](Self::part).
    pub(crate) fn trouble(&self) -> Option<PdTrouble> {
        if self.header.revision == PdRevision::Reserved {
            Some(PdTrouble::ReservedRevision)
        } else if self.kind == PdKind::Reserved {
            Some(PdTrouble::ReservedType)
        } else if self.class != PdClass::Extended && self.rest.len() != self.objects * OBJECT_LEN {
            Some(PdTrouble::WrongLength)
        } else {
            None
        }
    }

    /// The part of an extended message this frame carries.
    pub(crate) fn part(&self) -> Result<Part<'a>, PdTrouble> {
        let (head, rest) = self.rest.split_first_chunk::<HEADER_LEN>().ok_or(PdTrouble::WrongLength)?;
        let Extended { size, chunked, part, asks } = Extended::read(u16::from_le_bytes(*head));
        if usize::from(size.get()) > PD_DATA_MAX {
            return Err(PdTrouble::TooLong);
        }
        if asks {
            return self.holds(0).then_some(Part::Asked { part }).ok_or(PdTrouble::WrongLength);
        }
        let left = usize::from(size.get()).checked_sub(usize::from(part) * PART_MAX).ok_or(PdTrouble::WrongLength)?;
        let len = if chunked { left.min(PART_MAX) } else { left };
        if !self.holds(len) || (len == 0 && part > 0) {
            return Err(PdTrouble::WrongLength);
        }
        let data = rest.get(..len).ok_or(PdTrouble::WrongLength)?;
        Ok(Part::Data { part, size, data })
    }

    /// The frame is as long as an extended message with `len` bytes of data is: filled up to whole objects.
    fn holds(&self, len: usize) -> bool {
        self.rest.len() == (HEADER_LEN + len).next_multiple_of(OBJECT_LEN)
    }
}

/// The extended header, which follows the header of an extended message.
struct Extended {
    /// How long the whole message is.
    size: Bytes<u16>,
    /// It comes in parts.
    chunked: bool,
    /// Which part, from 0; 0 for a message in one piece.
    part: u8,
    /// It asks for that part.
    asks: bool,
}

impl Extended {
    /// Only a message in parts gives a meaning to the number of the part and to the bit that asks for it.
    fn read(head: u16) -> Self {
        let chunked = head >> 15 == 1;
        Self {
            size: Bytes::new(head & 0x1ff),
            chunked,
            part: if chunked { (head >> 11 & 0b1111) as u8 } else { 0 },
            asks: chunked && head >> 10 & 1 == 1,
        }
    }
}

/// Who sent the frame with the header `head`: the role bits mean another thing to a cable.
fn sender(packet: Option<PdPacket>, head: u16) -> PdSender {
    let high = head >> 8 & 1 == 1;
    match packet {
        None | Some(PdPacket::Sop | PdPacket::Other | PdPacket::Unknown(_)) => PdSender::Port {
            power: if high { PdPowerRole::Source } else { PdPowerRole::Sink },
            data: if head >> 5 & 1 == 1 { PdDataRole::Host } else { PdDataRole::Device },
        },
        Some(_) if high => PdSender::CablePlug,
        Some(_) => PdSender::PortToCable,
    }
}

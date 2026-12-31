//! Frames as Linux lays them out: a packet of a capture of link type 227 (`LINKTYPE_CAN_SOCKETCAN`), and the error frames
//! that such a capture shares with `candump -l`.
//!
//! A packet is the identifier with three flags above it, big endian, the length, the flags of CAN FD, two bytes more, and
//! the data. The classes and bytes of an error frame are those of `linux/can/error.h`.

use super::{BusFault, Event, LineFault, UNSPECIFIC, frame_of};
use ww_api::prelude::U4;
use ww_can_bus::{CanId, Direction, ErrorState, FrameKind, ProtocolError, Status};

/// The flags above an identifier: 29 bits, a remote frame, an error frame.
const EXTENDED_BIT: u32 = 0x8000_0000;
const REMOTE_BIT: u32 = 0x4000_0000;
pub(super) const ERROR_BIT: u32 = 0x2000_0000;
/// The bits of an identifier, and of the classes of an error frame.
const ID_BITS: u32 = 0x1FFF_FFFF;

/// The flags of a CAN FD frame: the data faster, the sender passive, and that it is one.
const FD_BRS: u8 = 0x01;
const FD_ESI: u8 = 0x02;
const FD_FRAME: u8 = 0x04;
/// Most bytes of a classic frame.
const CLASSIC_MAX: u8 = 8;

/// Classes of an error frame, by the bits of its identifier.
const NOT_SENT: u32 = 0x001;
const CONTROLLER: u32 = 0x004;
const PROTOCOL: u32 = 0x008;
const NO_ACK: u32 = 0x020;
const BUS_OFF: u32 = 0x040;
const RESTARTED: u32 = 0x100;

/// What the controller tells, in the second byte.
const RECEIVE_OVERFLOW: u8 = 0x01;
const SEND_OVERFLOW: u8 = 0x02;
const WARNING: u8 = 0x04 | 0x08;
const PASSIVE: u8 = 0x10 | 0x20;
const ACTIVE: u8 = 0x40;

/// The kinds of a protocol error, in the third byte. The one of a bit that is not named is not here.
const KINDS: [(u8, ProtocolError); 4] = [
    (0x04, ProtocolError::Stuff),
    (0x02, ProtocolError::Form),
    (0x10, ProtocolError::Bit1),
    (0x08, ProtocolError::Bit0),
];
/// Of the third byte: the controller was sending.
const WHILE_SENDING: u8 = 0x80;
/// Where in the frame the error was, in the fourth byte, where that says the kind: the CRC, the acknowledge.
const AT_CRC: u8 = 0x08;
const AT_ACK: u8 = 0x19;

/// What the bytes of a captured packet of link type 227 tell. It does not say whether this PC sent the frame, so none counts
/// as sent.
///
/// # Errors
///
/// It is cut, or no bus carries such a frame.
pub fn captured(packet: &[u8]) -> Result<Event, LineFault> {
    let (id, rest) = packet.split_first_chunk::<4>().ok_or(LineFault::Identifier)?;
    let ([length, flags, _, long_code], data) = rest.split_first_chunk::<4>().ok_or(LineFault::Data)?;
    let id = u32::from_be_bytes(*id);
    let whole = data.get(..usize::from(*length)).ok_or(LineFault::Data);
    if id & ERROR_BIT != 0 {
        return Ok(Event::Fault(bus_fault(id, whole?)));
    }
    let known = id_of(id).ok_or(LineFault::Identifier)?;
    let (kind, data) = if id & REMOTE_BIT != 0 {
        // the length it asks for, without data
        (FrameKind::Remote { len: U4::new(*length).ok_or(LineFault::Data)? }, Vec::new())
    } else {
        (kind_of(*length, *flags, *long_code), whole?.to_vec())
    };
    let frame = frame_of(known, kind, data)?;
    Ok(Event::Frame { frame, is_sent: false })
}

/// The identifier in `word`, below its flags.
fn id_of(word: u32) -> Option<CanId> {
    let number = word & ID_BITS;
    if word & EXTENDED_BIT != 0 {
        CanId::extended(number)
    } else {
        u16::try_from(number).ok().and_then(CanId::standard)
    }
}

/// The kind of a frame with data of `length`.
fn kind_of(length: u8, flags: u8, long_code: u8) -> FrameKind {
    // older captures leave the flag out
    if flags & FD_FRAME != 0 || length > CLASSIC_MAX {
        return FrameKind::Fd { brs: flags & FD_BRS != 0, esi: flags & FD_ESI != 0 };
    }
    match U4::new(long_code) {
        Some(dlc) if length == CLASSIC_MAX && long_code > CLASSIC_MAX => FrameKind::DataLongDlc { dlc },
        _ => FrameKind::Data,
    }
}

/// What the error frame of these `classes` with these `data` tells.
pub(super) fn bus_fault(classes: u32, data: &[u8]) -> BusFault {
    let byte = |at: usize| data.get(at).copied().unwrap_or(0);
    let controller = if classes & CONTROLLER != 0 { byte(1) } else { 0 };
    let is_overrun = controller & RECEIVE_OVERFLOW != 0;
    let status = state_of(classes, controller).map(|state| Status {
        state,
        tec: byte(6),
        rec: byte(7),
        last_error: None,
        last_data_error: None,
    });
    if classes & (PROTOCOL | NO_ACK) != 0 {
        let (kind, dir) = protocol_error(classes, byte(2), byte(3));
        return BusFault { status, is_overrun, ..BusFault::error(kind, dir) };
    }
    if status.is_some() || is_overrun {
        return BusFault { error: None, status, is_overrun };
    }
    // the rest, such as a transceiver's fault, has no kind of its own
    let is_sending = classes & NOT_SENT != 0 || controller & SEND_OVERFLOW != 0;
    BusFault::error(UNSPECIFIC, if is_sending { Direction::Tx } else { Direction::Rx })
}

/// The state the controller went to, the worst of those told.
const fn state_of(classes: u32, controller: u8) -> Option<ErrorState> {
    if classes & BUS_OFF != 0 {
        Some(ErrorState::BusOff)
    } else if controller & PASSIVE != 0 {
        Some(ErrorState::Passive)
    } else if controller & WARNING != 0 {
        Some(ErrorState::Warning)
    } else if controller & ACTIVE != 0 || classes & RESTARTED != 0 {
        Some(ErrorState::Active)
    } else {
        None
    }
}

/// The kind of a protocol error, and what the controller did.
fn protocol_error(classes: u32, flags: u8, place: u8) -> (ProtocolError, Direction) {
    // only a sender misses the acknowledge
    if classes & NO_ACK != 0 {
        return (ProtocolError::Ack, Direction::Tx);
    }
    let named = KINDS.iter().find(|(flag, _)| flags & flag != 0).map(|(_, kind)| *kind);
    let kind = named.unwrap_or(match place {
        AT_CRC => ProtocolError::Crc,
        AT_ACK => ProtocolError::Ack,
        _ => UNSPECIFIC,
    });
    let dir = if flags & WHILE_SENDING != 0 { Direction::Tx } else { Direction::Rx };
    (kind, dir)
}

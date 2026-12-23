//! USB Power Delivery messages, as the decoder writes them: a span item of a port's PD track (DEC-5).
//!
//! The payload is a [PdMessage] in shrink_wrap bytes, with its span too. It keeps the frame's bytes, so nothing the
//! decoder could not read is lost, and what the bytes say as typed values: who sent it, the supplies offered, the
//! supply asked for. The names of the fields and codes are those of the USB PD specification, revision 3.2.

mod kind;
#[cfg(feature = "std")]
mod text;

pub use kind::PdClass;
use ww_api::prelude::*;
use ww_si::{Bytes, Fixed, Nanos, prefix, units};

/// The path of a message's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const PD_MESSAGE_PATH: &str = "pd::PdMessage";

/// Most bytes of one frame: the header and seven objects.
pub const PD_FRAME_MAX: usize = 30;
/// Most supplies of one list: seven of the standard range, then up to four of the extended one.
pub const PD_SUPPLIES_MAX: usize = 11;
/// Most abilities one list of supplies says.
pub const PD_ABILITIES_MAX: usize = 12;
/// Most wishes one request says.
pub const PD_WISHES_MAX: usize = 8;
/// Most objects of one message.
pub const PD_OBJECTS_MAX: usize = 7;
/// Most bytes of an extended message, all of its parts together.
pub const PD_DATA_MAX: usize = 260;

/// A voltage of a supply or a request.
pub type PdVoltage = Fixed<units::Volt, prefix::Milli, u32>;
/// A current of a supply or a request.
pub type PdCurrent = Fixed<units::Ampere, prefix::Milli, u32>;
/// A power of a supply or a request.
pub type PdPower = Fixed<units::Watt, prefix::Milli, u32>;

/// One message of USB Power Delivery, or a reset, as a port's PD track stores it.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated PdMessageOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PdMessage<'i> {
    /// When its first frame was logged, from the session's zero.
    pub start: Nanos<i64>,
    /// When it ended, from the session's zero; never before `start`.
    pub end: Nanos<i64>,
    /// The connector of the device it was on.
    pub port: PdPort,
    /// Which way it went.
    pub direction: PdDirection,
    /// Whom the packet was for; none for a reset and for a frame that arrived broken.
    pub packet: Option<PdPacket>,
    /// What it is.
    pub kind: PdKind,
    /// The header; none for a reset and for a frame too short for one.
    pub header: Option<PdHeader>,
    /// Whether the other side confirmed it.
    pub receipt: PdReceipt,
    /// What it says.
    pub body: PdBody<'i>,
    /// The frame as on the wire: header, then objects; of a message in parts, the frame of this part.
    pub bytes: MaxLen<RefVec<'i, u8>, PD_FRAME_MAX>,
}

/// A connector of the device.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdPort {
    /// The plug, where the board under test is.
    Plug,
    /// The connector to the PC.
    Host,
    /// One this version has no name for.
    Other,
}

/// Which way a message went, seen from the device that logged it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdDirection {
    /// The device heard it.
    Received,
    /// The device sent it.
    Sent,
}

/// Whom a packet is for: the start of packet, SOP, it begins with.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdPacket {
    /// The port at the other end.
    Sop,
    /// The near plug of the cable.
    SopPrime,
    /// The far plug of the cable.
    SopDoublePrime,
    /// The near plug, for debugging.
    SopPrimeDebug,
    /// The far plug, for debugging.
    SopDoublePrimeDebug,
    /// One this version has no name for.
    Other,
}

/// What a message is, by the name the specification gives it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u8)]
pub enum PdKind {
    /// A frame that says no type: broken on the way or too short.
    Unread,
    /// A type the specification keeps for later.
    Reserved,
    /// A hard reset: both ends start over and VBUS goes off.
    HardReset,
    /// A cable reset: the plugs of the cable start over.
    CableReset,
    /// The receipt of a message; an item of its own only when the message it answers was not heard.
    GoodCrc,
    /// The source asks for less power.
    GotoMin,
    /// Yes to a request.
    Accept,
    /// No to a request.
    Reject,
    /// The source is still there; of the first revisions.
    Ping,
    /// The power is as agreed.
    PsRdy,
    /// Asks what the source offers.
    GetSourceCap,
    /// Asks what the sink needs.
    GetSinkCap,
    /// Asks to swap who is the USB host.
    DrSwap,
    /// Asks to swap who gives the power.
    PrSwap,
    /// Asks to swap who feeds the cable.
    VconnSwap,
    /// Not now; ask again later.
    Wait,
    /// Both ends start the talk over, the power stays.
    SoftReset,
    /// Asks to reset the USB data connection.
    DataReset,
    /// The reset of the data connection is done.
    DataResetComplete,
    /// The other side does not know the message.
    NotSupported,
    /// Asks for the source's details.
    GetSourceCapExtended,
    /// Asks for the status.
    GetStatus,
    /// The fast swap of who gives the power.
    FrSwap,
    /// Asks for the state of a programmable supply.
    GetPpsStatus,
    /// Asks for the country codes.
    GetCountryCodes,
    /// Asks for the sink's details.
    GetSinkCapExtended,
    /// Asks how much power the source really has.
    GetSourceInfo,
    /// Asks which revision the other side speaks.
    GetRevision,
    /// What the source offers.
    SourceCapabilities,
    /// The sink takes one of the offers.
    Request,
    /// A test of the wire.
    Bist,
    /// What the sink needs.
    SinkCapabilities,
    /// The state of a battery.
    BatteryStatus,
    /// Something changed at the other side.
    Alert,
    /// Asks for what a country requires.
    GetCountryInfo,
    /// The host enters a USB mode.
    EnterUsb,
    /// The sink takes an offer of the extended power range.
    EprRequest,
    /// Enters or leaves the extended power range.
    EprMode,
    /// How much power the source really has.
    SourceInfo,
    /// Which revision the sender speaks.
    Revision,
    /// A message a vendor or a mode defines, and the cable's identity.
    VendorDefined,
    /// The source's details.
    SourceCapabilitiesExtended,
    /// The status.
    Status,
    /// Asks for a battery's details.
    GetBatteryCap,
    /// Asks for a battery's state.
    GetBatteryStatus,
    /// A battery's details.
    BatteryCapabilities,
    /// Asks who made it.
    GetManufacturerInfo,
    /// Who made it.
    ManufacturerInfo,
    /// A question of the authentication.
    SecurityRequest,
    /// An answer of the authentication.
    SecurityResponse,
    /// A step of a firmware update, asked.
    FirmwareUpdateRequest,
    /// A step of a firmware update, answered.
    FirmwareUpdateResponse,
    /// The state of a programmable supply.
    PpsStatus,
    /// What a country requires.
    CountryInfo,
    /// The countries it is made for.
    CountryCodes,
    /// The sink's details.
    SinkCapabilitiesExtended,
    /// A control message of the extended power range.
    ExtendedControl,
    /// What the source offers, with the extended power range.
    EprSourceCapabilities,
    /// What the sink needs, with the extended power range.
    EprSinkCapabilities,
    /// A long message a vendor defines.
    VendorDefinedExtended,
}

/// The header of a message.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq))]
pub struct PdHeader {
    /// The revision of the specification its sender speaks.
    pub revision: PdRevision,
    /// The message's number, 0 to 7: its receipt carries the same.
    pub number: u8,
    /// Who sent it.
    pub sender: PdSender,
}

/// A revision of the specification.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdRevision {
    /// Revision 1.0.
    R1,
    /// Revision 2.0.
    R2,
    /// Revision 3.0 or later.
    R3,
    /// The code the specification keeps for later.
    Reserved,
}

/// Who sent a message.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdSender {
    /// A port, to the port at the other end.
    Port {
        /// Whether it gives or takes the power.
        power: PdPowerRole,
        /// Whether it is the USB host.
        data: PdDataRole,
    },
    /// A port, to a plug of the cable.
    PortToCable,
    /// A plug of the cable.
    CablePlug,
}

/// Whether a port gives or takes the power.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdPowerRole {
    /// It takes the power.
    Sink,
    /// It gives the power.
    Source,
}

/// The side of the USB data connection a port is on.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdDataRole {
    /// The USB device: UFP.
    Device,
    /// The USB host: DFP.
    Host,
}

/// Whether the other side confirmed a message with a `GoodCRC`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdReceipt {
    /// There is none to expect: a reset, a receipt itself, a broken frame.
    NotExpected,
    /// It came.
    Came {
        /// How long after the message was logged.
        after: Nanos<i64>,
    },
    /// None came: the sender repeats the message or gives up.
    Missing,
    /// The log broke off before it could come.
    Unseen,
    /// The message itself never went out whole.
    NotSent,
}

/// What a message says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum PdBody<'i> {
    /// Its kind says it all.
    Nothing,
    /// The supplies a source offers.
    Offer {
        /// The supplies in their order; a request names one by its place, from 1.
        supplies: MaxLen<RefVec<'i, PdSupply>, PD_SUPPLIES_MAX>,
        /// What else the source can do.
        abilities: MaxLen<RefVec<'i, PdAbility>, PD_ABILITIES_MAX>,
    },
    /// The supplies a sink can work with.
    Need {
        /// The supplies in their order.
        supplies: MaxLen<RefVec<'i, PdSupply>, PD_SUPPLIES_MAX>,
        /// What else the sink can do.
        abilities: MaxLen<RefVec<'i, PdAbility>, PD_ABILITIES_MAX>,
    },
    /// The offer a sink takes.
    Take {
        /// The place of the offer in the source's list, from 1.
        place: u8,
        /// The offer at that place.
        offer: PdTaken,
        /// How much of it.
        asked: PdAsked,
        /// What else the request says.
        wishes: MaxLen<RefVec<'i, PdWish>, PD_WISHES_MAX>,
    },
    /// A message of a vendor or a mode.
    Vendor {
        /// Its first object.
        vendor: PdVendor,
        /// The objects after it, as on the wire.
        objects: MaxLen<RefVec<'i, u32>, PD_OBJECTS_MAX>,
    },
    /// Objects this version does not take apart.
    Objects {
        /// The objects, as on the wire.
        objects: MaxLen<RefVec<'i, u32>, PD_OBJECTS_MAX>,
    },
    /// The data of an extended message, all parts together.
    Data {
        /// The data.
        data: MaxLen<RefVec<'i, u8>, PD_DATA_MAX>,
    },
    /// A part of an extended message; the item of the last part holds the whole message.
    Part {
        /// Which part, from 0.
        part: u8,
        /// How long the whole message is.
        size: Bytes<u16>,
    },
    /// Asks for the next part of an extended message.
    PartAsked {
        /// Which part, from 0.
        part: u8,
    },
    /// The frame could not be read.
    Unreadable {
        /// Why.
        trouble: PdTrouble,
    },
}

/// One supply of a list.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdSupply {
    /// One voltage.
    Fixed {
        /// The voltage.
        voltage: PdVoltage,
        /// The most current; of a sink, what it runs with.
        current: PdCurrent,
    },
    /// A battery.
    Battery {
        /// The lowest voltage.
        lowest: PdVoltage,
        /// The highest voltage.
        highest: PdVoltage,
        /// The most power; of a sink, what it runs with.
        power: PdPower,
    },
    /// A voltage anywhere in a range, not adjustable.
    Variable {
        /// The lowest voltage.
        lowest: PdVoltage,
        /// The highest voltage.
        highest: PdVoltage,
        /// The most current; of a sink, what it runs with.
        current: PdCurrent,
    },
    /// A programmable supply (PPS): the sink sets voltage and current limit in small steps.
    Programmable {
        /// The lowest voltage.
        lowest: PdVoltage,
        /// The highest voltage.
        highest: PdVoltage,
        /// The most current.
        current: PdCurrent,
        /// The source may give less than this current at high voltage.
        limited: bool,
    },
    /// An adjustable supply of the extended power range (EPR AVS).
    AdjustableEpr {
        /// The lowest voltage.
        lowest: PdVoltage,
        /// The highest voltage.
        highest: PdVoltage,
        /// The most power.
        power: PdPower,
    },
    /// An adjustable supply of the standard power range (SPR AVS), from 9 V.
    AdjustableSpr {
        /// The most current up to 15 V.
        low: PdCurrent,
        /// The most current up to 20 V; none when it ends at 15 V.
        high: PdCurrent,
    },
    /// A place left empty.
    Empty,
    /// A kind of supply the specification keeps for later.
    Reserved {
        /// The object, as on the wire.
        object: u32,
    },
}

/// What the first supply of a list says about its port.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u8)]
pub enum PdAbility {
    /// It can give and take power.
    DualRolePower,
    /// The sink must follow the rules of USB suspend.
    UsbSuspend,
    /// It has power from outside, enough for all it does.
    Unconstrained,
    /// It has USB data.
    UsbData,
    /// It can be USB host and device.
    DualRoleData,
    /// It takes long messages in one piece.
    LongMessages,
    /// It has the extended power range (EPR), above 20 V.
    ExtendedRange,
    /// The sink needs more than 5 V to work fully.
    NeedsMore,
    /// It takes over the supply in a fast swap, at the USB default current.
    FastSwapDefault,
    /// It takes over the supply in a fast swap, at 1.5 A.
    FastSwap1500,
    /// It takes over the supply in a fast swap, at 3 A.
    FastSwap3000,
}

/// The offer a request names.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdTaken {
    /// This one.
    Offer {
        /// The supply.
        supply: PdSupply,
    },
    /// The source's list was not heard, so the request cannot be read in full.
    NotHeard,
    /// The source's list has no offer at this place.
    NoSuchOffer,
}

/// How much a request asks for.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdAsked {
    /// A current, of a supply with one voltage or a range.
    Current {
        /// What the sink runs with.
        now: PdCurrent,
        /// The most it could use; with [CanGiveBack](PdWish::CanGiveBack) the least it can go down to.
        limit: PdCurrent,
    },
    /// A power, of a battery.
    Power {
        /// What the sink runs with.
        now: PdPower,
        /// The most it could use; with [CanGiveBack](PdWish::CanGiveBack) the least it can go down to.
        limit: PdPower,
    },
    /// A voltage and a current, of an adjustable supply.
    Adjusted {
        /// The voltage to set.
        voltage: PdVoltage,
        /// The most current it takes.
        current: PdCurrent,
    },
    /// What the numbers mean depends on the offer, which is not known.
    Unread {
        /// The object, as on the wire.
        object: u32,
    },
}

/// What a request says beside its numbers.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u8)]
pub enum PdWish {
    /// It goes down to its least on `GotoMin`.
    CanGiveBack,
    /// No offer gives all it needs.
    Mismatch,
    /// It has USB data.
    UsbData,
    /// It asks to keep the power in USB suspend.
    NoUsbSuspend,
    /// It takes long messages in one piece.
    LongMessages,
    /// It has the extended power range (EPR), above 20 V.
    ExtendedRange,
}

/// The first object of a vendor's message.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdVendor {
    /// The commands the specification defines, and those of modes.
    Structured {
        /// Who defines the command: a USB vendor or standard ID, 0xFF00 for the specification itself.
        svid: u16,
        /// The command's code.
        command: u8,
        /// Whether it asks or answers.
        step: PdStep,
        /// The place of the mode it is about, from 1; 0 for none.
        place: u8,
    },
    /// A format of the vendor's own.
    Unstructured {
        /// The vendor's USB ID.
        svid: u16,
        /// The 15 bits the vendor uses as it likes.
        word: u16,
    },
}

/// Whether a vendor's command asks or answers.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdStep {
    /// It asks.
    Ask,
    /// It answers yes: ACK.
    Ack,
    /// It answers no: NAK.
    Nak,
    /// It has no time now: BUSY.
    Busy,
}

/// Why a frame could not be read.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Copy, Clone, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PdTrouble {
    /// It arrived broken: a wrong checksum, or too fast for the receiver.
    Broken,
    /// It is too short for a header.
    TooShort,
    /// Its length is not what its header says.
    WrongLength,
    /// Its header names a revision that does not exist.
    ReservedRevision,
    /// Its header names a type that does not exist.
    ReservedType,
    /// It says it is longer than a message can be.
    TooLong,
    /// An earlier part of the message was not heard.
    PartMissing,
}

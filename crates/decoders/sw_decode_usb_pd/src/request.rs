//! The request of a sink, and the first object of a vendor's message (USB PD R3.2, sections 6.4.2 and 6.4.4).

use crate::bits::Bits;
use crate::supply::{amperes, volts, watts};
use alloc::vec::Vec;
use sw_items::pd::{PdAsked, PdCurrent, PdPower, PdStep, PdSupply, PdTaken, PdVendor, PdVoltage, PdWish};

/// What a request says beside its numbers, by its bit.
const WISHES: [(u32, PdWish); 6] = [
    (27, PdWish::CanGiveBack),
    (26, PdWish::Mismatch),
    (25, PdWish::UsbData),
    (24, PdWish::NoUsbSuspend),
    (23, PdWish::LongMessages),
    (22, PdWish::ExtendedRange),
];

/// The place in the source's list that the request `object` names, from 1.
pub(crate) fn place(object: u32) -> u8 {
    Bits(object).field(31, 28) as u8
}

/// What the request `object` says beside its numbers.
pub(crate) fn wishes(object: u32) -> Vec<PdWish> {
    let set = WISHES.iter().filter(|(bit, _)| Bits(object).flag(*bit));
    set.map(|(_, wish)| *wish).collect()
}

/// How much of `offer` the request `object` asks for: the kind of supply says what its bits mean.
pub(crate) fn asked(object: u32, offer: PdTaken) -> PdAsked {
    let bits = Bits(object);
    let PdTaken::Offer { supply } = offer else {
        return PdAsked::Unread { object };
    };
    let adjusted = |step| PdAsked::Adjusted {
        voltage: volts(step, bits.field(20, 9)),
        current: amperes(PdCurrent::new(50), bits.field(6, 0)),
    };
    match supply {
        PdSupply::Fixed { .. } | PdSupply::Variable { .. } => PdAsked::Current {
            now: amperes(PdCurrent::new(10), bits.field(19, 10)),
            limit: amperes(PdCurrent::new(10), bits.field(9, 0)),
        },
        PdSupply::Battery { .. } => PdAsked::Power {
            now: watts(PdPower::new(250), bits.field(19, 10)),
            limit: watts(PdPower::new(250), bits.field(9, 0)),
        },
        PdSupply::Programmable { .. } => adjusted(PdVoltage::new(20)),
        PdSupply::AdjustableEpr { .. } | PdSupply::AdjustableSpr { .. } => adjusted(PdVoltage::new(25)),
        PdSupply::Empty | PdSupply::Reserved { .. } | PdSupply::Unknown(_) => PdAsked::Unread { object },
    }
}

/// The first object of a vendor's message.
pub(crate) fn vendor(object: u32) -> PdVendor {
    let bits = Bits(object);
    let svid = bits.field(31, 16) as u16;
    if !bits.flag(15) {
        return PdVendor::Unstructured { svid, word: bits.field(14, 0) as u16 };
    }
    PdVendor::Structured {
        svid,
        command: bits.field(4, 0) as u8,
        step: match bits.field(7, 6) {
            0 => PdStep::Ask,
            1 => PdStep::Ack,
            2 => PdStep::Nak,
            _ => PdStep::Busy,
        },
        place: bits.field(10, 8) as u8,
    }
}

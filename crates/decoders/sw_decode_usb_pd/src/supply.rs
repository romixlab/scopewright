//! The supplies of a list: what a source offers or a sink needs (USB PD R3.2, section 6.4.1).

use crate::bits::Bits;
use alloc::vec::Vec;
use sw_items::pd::{PdAbility, PdCurrent, PdPower, PdSupply, PdVoltage};

/// The abilities of a source, by the bit of its first supply.
const SOURCE: [(u32, PdAbility); 7] = [
    (29, PdAbility::DualRolePower),
    (28, PdAbility::UsbSuspend),
    (27, PdAbility::Unconstrained),
    (26, PdAbility::UsbData),
    (25, PdAbility::DualRoleData),
    (24, PdAbility::LongMessages),
    (23, PdAbility::ExtendedRange),
];
/// The abilities of a sink, by the bit of its first supply.
const SINK: [(u32, PdAbility); 5] = [
    (29, PdAbility::DualRolePower),
    (28, PdAbility::NeedsMore),
    (27, PdAbility::Unconstrained),
    (26, PdAbility::UsbData),
    (25, PdAbility::DualRoleData),
];

/// Whose supplies a list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// A source's.
    Source,
    /// A sink's.
    Sink,
}

/// `steps` of `step`.
pub(crate) fn volts(step: PdVoltage, steps: u32) -> PdVoltage {
    step.saturating_mul(steps)
}

/// `steps` of `step`.
pub(crate) fn amperes(step: PdCurrent, steps: u32) -> PdCurrent {
    step.saturating_mul(steps)
}

/// `steps` of `step`.
pub(crate) fn watts(step: PdPower, steps: u32) -> PdPower {
    step.saturating_mul(steps)
}

/// The supply `object` describes.
pub(crate) fn supply(object: u32) -> PdSupply {
    let bits = Bits(object);
    if object == 0 {
        return PdSupply::Empty;
    }
    let voltage = |high, low| volts(PdVoltage::new(50), bits.field(high, low));
    let current = amperes(PdCurrent::new(10), bits.field(9, 0));
    match bits.field(31, 30) {
        0b00 => PdSupply::Fixed { voltage: voltage(19, 10), current },
        0b01 => PdSupply::Battery {
            lowest: voltage(19, 10),
            highest: voltage(29, 20),
            power: watts(PdPower::new(250), bits.field(9, 0)),
        },
        0b10 => PdSupply::Variable {
            lowest: voltage(19, 10),
            highest: voltage(29, 20),
            current,
        },
        _ => adjustable(bits),
    }
}

/// An adjustable supply, whose kind is in two more bits.
fn adjustable(bits: Bits) -> PdSupply {
    let voltage = |high, low| volts(PdVoltage::new(100), bits.field(high, low));
    match bits.field(29, 28) {
        0b00 => PdSupply::Programmable {
            lowest: voltage(15, 8),
            highest: voltage(24, 17),
            current: amperes(PdCurrent::new(50), bits.field(6, 0)),
            limited: bits.flag(27),
        },
        0b01 => PdSupply::AdjustableEpr {
            lowest: voltage(15, 8),
            highest: voltage(25, 17),
            power: watts(PdPower::new(1000), bits.field(7, 0)),
        },
        0b10 => PdSupply::AdjustableSpr {
            low: amperes(PdCurrent::new(10), bits.field(19, 10)),
            high: amperes(PdCurrent::new(10), bits.field(9, 0)),
        },
        _ => PdSupply::Reserved { object: bits.0 },
    }
}

/// What the first supply `object` says about the port of `side`; nothing unless it is a fixed one.
pub(crate) fn abilities(side: Side, object: u32) -> Vec<PdAbility> {
    let bits = Bits(object);
    if bits.field(31, 30) != 0 {
        return Vec::new();
    }
    let named: &[(u32, PdAbility)] = match side {
        Side::Source => &SOURCE,
        Side::Sink => &SINK,
    };
    let set = named.iter().filter(|(bit, _)| bits.flag(*bit)).map(|(_, ability)| *ability);
    let swap = match (side, bits.field(24, 23)) {
        (Side::Sink, 1) => Some(PdAbility::FastSwapDefault),
        (Side::Sink, 2) => Some(PdAbility::FastSwap1500),
        (Side::Sink, 3) => Some(PdAbility::FastSwap3000),
        _ => None,
    };
    set.chain(swap).collect()
}

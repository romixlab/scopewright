//! Lists of supplies, and vendors' messages.

use crate::wire::{Wire, only};
use portwright_api::{PdPort, PdSop};
use sw_items::pd::{
    PdAbility, PdBodyOwned, PdCurrent, PdDataRole, PdKind, PdPower, PdPowerRole, PdRevision, PdSender, PdStep, PdSupply, PdVendor,
    PdVoltage,
};

fn fixed(voltage: PdVoltage, current: PdCurrent) -> PdSupply {
    PdSupply::Fixed { voltage, current }
}

#[test]
fn a_charger_offers_fixed_and_adjustable_supplies() {
    let message = only("a161 2c910108 2cd10200 2cb10400 f4410600 6421a4c1 f4d107e0");
    assert_eq!(message.kind, PdKind::SourceCapabilities);
    let PdBodyOwned::Offer { supplies, abilities } = &message.body else {
        panic!("{message:?}");
    };
    let three = PdCurrent::new(3000);
    let wanted = [
        fixed(PdVoltage::new(5000), three),
        fixed(PdVoltage::new(9000), three),
        fixed(PdVoltage::new(15000), three),
        fixed(PdVoltage::new(20000), PdCurrent::new(5000)),
        PdSupply::Programmable {
            lowest: PdVoltage::new(3300),
            highest: PdVoltage::new(21000),
            current: PdCurrent::new(5000),
            limited: false,
        },
        PdSupply::AdjustableSpr {
            low: PdCurrent::new(5000),
            high: PdCurrent::new(5000),
        },
    ];
    assert_eq!(supplies.as_slice(), wanted);
    assert_eq!(abilities.as_slice(), [PdAbility::Unconstrained]);
}

#[test]
fn the_header_says_who_sent_it() {
    let header = only("a111 32900100").header.expect("a header");
    assert_eq!(header.revision, PdRevision::R3);
    assert_eq!(header.number, 0);
    let source = PdSender::Port {
        power: PdPowerRole::Source,
        data: PdDataRole::Host,
    };
    assert_eq!(header.sender, source);
}

#[test]
fn a_sink_says_what_it_needs() {
    let message = only("8430 2c910134 b4900159 9690018f");
    let PdBodyOwned::Need { supplies, abilities } = &message.body else {
        panic!("{message:?}");
    };
    let (five, twenty) = (PdVoltage::new(5000), PdVoltage::new(20000));
    let battery = PdSupply::Battery {
        lowest: five,
        highest: twenty,
        power: PdPower::new(45000),
    };
    let range = PdSupply::Variable {
        lowest: five,
        highest: PdVoltage::new(12000),
        current: PdCurrent::new(1500),
    };
    assert_eq!(supplies.as_slice(), [fixed(five, PdCurrent::new(3000)), battery, range]);
    assert_eq!(abilities.as_slice(), [PdAbility::DualRolePower, PdAbility::NeedsMore, PdAbility::UsbData]);
}

#[test]
fn a_cable_answers_who_it_is() {
    let mut wire = Wire::new();
    wire.received_on(PdPort::Plug, PdSop::SopPrime, "8f51 41a800ff 34126018 a0860100 03020100 43260a12");
    let messages = wire.finish();
    assert_eq!(messages[0].header.expect("a header").sender, PdSender::CablePlug);
    let PdBodyOwned::Vendor { vendor, objects } = &messages[0].body else {
        panic!("{messages:?}");
    };
    let identity = PdVendor::Structured {
        svid: 0xff00,
        command: 1,
        step: PdStep::Ack,
        place: 0,
    };
    assert_eq!(*vendor, identity);
    assert_eq!(objects.len(), 4);
    assert_eq!(objects[0], 0x1860_1234);
}

#[test]
fn a_vendors_own_format_keeps_its_bits() {
    let message = only("af21 05003412 efbeadde");
    let PdBodyOwned::Vendor { vendor, objects } = &message.body else {
        panic!("{message:?}");
    };
    assert_eq!(*vendor, PdVendor::Unstructured { svid: 0x1234, word: 5 });
    assert_eq!(objects.as_slice(), [0xdead_beef]);
}

#[test]
fn an_object_it_does_not_take_apart_is_kept() {
    let message = only("8a10 00008c01");
    assert_eq!(message.kind, PdKind::EprMode);
    assert!(matches!(&message.body, PdBodyOwned::Objects { objects } if objects.as_slice() == [0x018c_0000]), "{message:?}");
}

//! Requests: read with the offers before them, and never with offers that no longer hold.

use crate::wire::{ACCEPT, OFFER, REQUEST, Wire};
use portwright_api::{CcPolarity, PdEvent, PdPort, PdSop, PdTxOutcome};
use sw_items::pd::{PdAsked, PdBodyOwned, PdCurrent, PdKind, PdMessageOwned, PdPower, PdSupply, PdTaken, PdVoltage, PdWish};

/// What the last message, a request, takes and asks.
fn last(wire: Wire) -> (PdTaken, PdAsked) {
    let messages = wire.finish();
    match messages.last() {
        Some(PdMessageOwned {
            body: PdBodyOwned::Take { offer, asked, .. },
            ..
        }) => (*offer, *asked),
        other => panic!("no request: {other:?}"),
    }
}

#[test]
fn a_request_names_the_offer_and_how_much_of_it() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.received("8100");
    wire.received(REQUEST);
    wire.sent("a101");
    wire.sent(ACCEPT);
    let messages = wire.finish();
    let kinds: Vec<_> = messages.iter().map(|message| message.kind).collect();
    assert_eq!(kinds, [PdKind::SourceCapabilities, PdKind::Request, PdKind::Accept]);
    let PdBodyOwned::Take { place, offer, asked, wishes } = &messages[1].body else {
        panic!("{messages:?}");
    };
    assert_eq!(*place, 1);
    let supply = PdSupply::Fixed {
        voltage: PdVoltage::new(5000),
        current: PdCurrent::new(500),
    };
    assert_eq!(*offer, PdTaken::Offer { supply });
    let wanted = PdAsked::Current {
        now: PdCurrent::new(500),
        limit: PdCurrent::new(3000),
    };
    assert_eq!(*asked, wanted);
    assert_eq!(wishes.as_slice(), [PdWish::Mismatch, PdWish::UsbData, PdWish::NoUsbSuspend]);
    assert_eq!(messages[1].line(), "Request: takes offer 1, 5 V, with 0.50 A");
}

#[test]
fn a_request_of_a_battery_asks_for_power() {
    let mut wire = Wire::new();
    wire.sent("a121 2c910108 b4900159");
    wire.received("8210 b4e00120");
    let wanted = PdAsked::Power {
        now: PdPower::new(30000),
        limit: PdPower::new(45000),
    };
    assert_eq!(last(wire).1, wanted);
}

#[test]
fn a_request_of_an_adjustable_supply_sets_voltage_and_current() {
    let offers = "a161 2c910108 2cd10200 2cb10400 f4410600 6421a4c1 f4d107e0";
    let set = [("8210 3c840350", PdVoltage::new(9000)), ("8210 3cb00460", PdVoltage::new(15000))];
    for (request, voltage) in set {
        let mut wire = Wire::new();
        wire.sent(offers);
        wire.received(request);
        let current = PdCurrent::new(3000);
        assert_eq!(last(wire).1, PdAsked::Adjusted { voltage, current }, "{request}");
    }
}

#[test]
fn a_request_of_the_extended_range_brings_its_offer_along() {
    let mut wire = Wire::new();
    wire.received("8920 64c04890 8c9630d2");
    let (offer, asked) = last(wire);
    assert!(matches!(offer, PdTaken::Offer { supply: PdSupply::AdjustableEpr { .. } }), "{offer:?}");
    let wanted = PdAsked::Adjusted {
        voltage: PdVoltage::new(28000),
        current: PdCurrent::new(5000),
    };
    assert_eq!(asked, wanted);
}

#[test]
fn a_request_beyond_the_list_names_no_offer() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.received("8210 2cc90027");
    assert_eq!(last(wire).0, PdTaken::NoSuchOffer);
}

#[test]
fn offers_do_not_outlive_what_ends_the_talk() {
    let enders: [fn(&mut Wire); 4] = [
        |wire| wire.event(PdEvent::Detached),
        |wire| wire.event(PdEvent::Attached { cc: CcPolarity::Cc1 }),
        |wire| wire.event(PdEvent::HardResetRx),
        Wire::gap,
    ];
    for (nth, end) in enders.into_iter().enumerate() {
        let mut wire = Wire::new();
        wire.sent(OFFER);
        end(&mut wire);
        wire.received(REQUEST);
        let unread = PdAsked::Unread { object: 0x1700_c92c };
        assert_eq!(last(wire), (PdTaken::NotHeard, unread), "end {nth}");
    }
}

#[test]
fn offers_that_never_went_out_do_not_count() {
    let mut wire = Wire::new();
    wire.sent_with(PdTxOutcome::Discarded, OFFER);
    wire.received(REQUEST);
    assert_eq!(last(wire).0, PdTaken::NotHeard);
}

#[test]
fn the_offers_of_one_connector_are_not_those_of_the_other() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.received_on(PdPort::Host, PdSop::Sop, REQUEST);
    assert_eq!(last(wire).0, PdTaken::NotHeard);
}

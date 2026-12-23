//! Receipts: a `GoodCRC` belongs to the message it answers.

use crate::wire::{ACCEPT, OFFER, REQUEST, Wire};
use portwright_api::{PdEvent, PdPort, PdSop, PdTxOutcome};
use sw_items::pd::{PdKind, PdMessageOwned, PdReceipt};
use ww_si::Nanos;

fn receipts(messages: &[PdMessageOwned]) -> Vec<(PdKind, PdReceipt)> {
    messages.iter().map(|message| (message.kind, message.receipt)).collect()
}

const CAME: PdReceipt = PdReceipt::Came { after: Nanos::new(1_000_000) };

#[test]
fn a_receipt_is_part_of_its_message() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    assert_eq!(wire.written(), [], "its receipt can still come");
    wire.received("8100");
    assert_eq!(receipts(&wire.written()), [(PdKind::SourceCapabilities, CAME)]);
}

#[test]
fn a_receipt_of_another_number_stays_alone() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.received("8102");
    let wanted = [
        (PdKind::SourceCapabilities, PdReceipt::Missing),
        (PdKind::GoodCrc, PdReceipt::NotExpected),
    ];
    assert_eq!(receipts(&wire.finish()), wanted);
}

#[test]
fn the_next_message_ends_the_wait() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.sent(OFFER);
    assert_eq!(receipts(&wire.written()), [(PdKind::SourceCapabilities, PdReceipt::Missing)]);
}

#[test]
fn a_receipt_that_comes_far_too_late_is_none() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.wait(Nanos::new(20_000_000));
    wire.event(PdEvent::Vbus { on: true });
    assert_eq!(receipts(&wire.written()), [(PdKind::SourceCapabilities, PdReceipt::Missing)]);
}

#[test]
fn where_the_log_breaks_off_nobody_knows() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.gap();
    wire.received(REQUEST);
    let wanted = [
        (PdKind::SourceCapabilities, PdReceipt::Unseen),
        (PdKind::Request, PdReceipt::Unseen),
    ];
    assert_eq!(receipts(&wire.finish()), wanted);
}

#[test]
fn a_message_that_never_went_out_waits_for_nothing() {
    let mut wire = Wire::new();
    wire.sent_with(PdTxOutcome::Discarded, ACCEPT);
    assert_eq!(receipts(&wire.written()), [(PdKind::Accept, PdReceipt::NotSent)]);
}

#[test]
fn a_cable_confirms_what_a_port_asked_it() {
    let mut wire = Wire::new();
    // Discover Identity to the cable, and the plug's receipt: the device hears both
    wire.received_on(PdPort::Plug, PdSop::SopPrime, "8f10 01a000ff");
    wire.received_on(PdPort::Plug, PdSop::SopPrime, "8101");
    assert_eq!(receipts(&wire.written()), [(PdKind::VendorDefined, CAME)]);
}

#[test]
fn a_waiting_message_keeps_the_order_across_connectors() {
    let mut wire = Wire::new();
    wire.sent(OFFER);
    wire.received_on(PdPort::Host, PdSop::Sop, "a303");
    wire.received_on(PdPort::Host, PdSop::Sop, "a605");
    assert_eq!(wire.written(), [], "the first message still waits");
    wire.received("8100");
    let written = wire.written();
    let kinds: Vec<_> = written.iter().map(|message| message.kind).collect();
    assert_eq!(kinds, [PdKind::SourceCapabilities, PdKind::Accept]);
    assert!(written.is_sorted_by_key(|message| message.start), "{written:?}");
}

#[test]
fn a_connector_that_stays_silent_holds_back_only_so_many() {
    let mut wire = Wire::new();
    // all at the same instant, so the wait for the receipt never runs out
    wire.sent(OFFER);
    for _ in 0..40 {
        wire.wait(Nanos::new(-1_000_000));
        wire.received_on(PdPort::Host, PdSop::Sop, ACCEPT);
    }
    assert_eq!(wire.written()[0].receipt, PdReceipt::Unseen);
}

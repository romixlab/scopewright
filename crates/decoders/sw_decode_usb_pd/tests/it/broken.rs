//! Frames no message can be read from: each is an item that says why, and keeps the bytes.

use crate::wire::{OFFER, Wire, bytes, only};
use portwright_api::PdEvent;
use sw_item_text::ItemText as _;
use sw_items::pd::{PdBodyOwned, PdKind, PdReceipt, PdTrouble};

#[test]
fn a_frame_that_cannot_be_read_says_why() {
    let broken = [
        ("", PdTrouble::TooShort),
        ("a1", PdTrouble::TooShort),
        ("c300", PdTrouble::ReservedRevision),
        ("8d10 00000000", PdTrouble::ReservedType),
        // one object promised: none, half of one, two
        ("a111", PdTrouble::WrongLength),
        ("a111 3290", PdTrouble::WrongLength),
        ("a111 32900100 32900100", PdTrouble::WrongLength),
        ("a303 00000000", PdTrouble::WrongLength),
        // an extended message: no header of its own, longer than its data, more than 260 bytes
        ("8290", PdTrouble::WrongLength),
        ("8290 0280 0000 00000000", PdTrouble::WrongLength),
        ("8290 0581 0000", PdTrouble::TooLong),
    ];
    for (hex, trouble) in broken {
        let message = only(hex);
        assert_eq!(message.body, PdBodyOwned::Unreadable { trouble }, "{hex}");
        assert_eq!(message.bytes.as_slice(), bytes(hex), "{hex}");
    }
}

#[test]
fn a_frame_dropped_by_the_receiver_is_an_item() {
    let mut wire = Wire::new();
    wire.event(PdEvent::RxDiscarded);
    let messages = wire.written();
    assert_eq!(messages[0].kind, PdKind::Unread);
    assert_eq!(messages[0].body, PdBodyOwned::Unreadable { trouble: PdTrouble::Broken });
    assert_eq!(messages[0].line(), "Unreadable frame: it arrived broken");
}

#[test]
fn a_reset_is_an_item_of_its_own() {
    let mut wire = Wire::new();
    wire.event(PdEvent::HardResetTx);
    wire.event(PdEvent::CableResetRx);
    let messages = wire.written();
    let resets: Vec<_> = messages.iter().map(|message| (message.kind, message.receipt)).collect();
    assert_eq!(
        resets,
        [
            (PdKind::HardReset, PdReceipt::NotExpected),
            (PdKind::CableReset, PdReceipt::NotExpected)
        ]
    );
}

#[test]
fn after_a_broken_frame_it_goes_on() {
    let mut wire = Wire::new();
    wire.received("c300");
    wire.received(OFFER);
    assert_eq!(wire.finish()[1].kind, PdKind::SourceCapabilities);
}

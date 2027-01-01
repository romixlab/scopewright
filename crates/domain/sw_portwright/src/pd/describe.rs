//! A decoded USB PD message of a port's track as a person and an agent read it (DEC-5, AI-20).

use std::sync::Arc;
use sw_describe::{Describe, Description, FieldDef, Holds, ItemKind, Linked};
use sw_item_text::ItemText;
use sw_items::ITEMS_CRATE;
use sw_items::pd::{PD_MESSAGE_PATH, PdBodyOwned, PdClass, PdKind, PdMessageOwned, PdReceipt};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Class of a message that was read and did what it should.
const MESSAGE_USUAL: u8 = 0;
/// Class of a reset: the talk starts over.
const MESSAGE_RESET: u8 = 1;
/// Class of a frame that could not be read, and of a message without its receipt.
const MESSAGE_TROUBLE: u8 = 2;

inventory::submit!(Linked { make: || Arc::new(MessageDescriber) });

/// The fields of the messages of every kind: those of [ItemText::facts], each once.
const FIELDS: &[FieldDef] = &[
    FieldDef::text("way"),
    FieldDef::text("with"),
    FieldDef::text("from"),
    FieldDef::text("number"),
    FieldDef::text("revision"),
    FieldDef::text("receipt"),
    FieldDef::text("offer"),
    FieldDef::text("need"),
    FieldDef::text("takes"),
    FieldDef::text("could use"),
    FieldDef::text("can go down to"),
    FieldDef::text("says"),
    FieldDef::text("command"),
    FieldDef::text("objects"),
    FieldDef::bytes("data"),
    FieldDef::text("trouble"),
    FieldDef::bytes("bytes"),
];

/// Tells a [PdMessageOwned] in shrink_wrap bytes, as a port's PD track stores it.
#[derive(Clone, Copy, Debug, Default)]
struct MessageDescriber;

/// What the message of `bytes` is, by the header it starts with; its name is [PdKind::name].
pub fn kind_of(bytes: &[u8]) -> PdKind {
    let Some((head, _)) = bytes.split_first_chunk() else {
        return PdKind::Unread;
    };
    let head = u16::from_le_bytes(*head);
    let class = match (head >> 15, head >> 12 & 0b111) {
        (1, _) => PdClass::Extended,
        (_, 0) => PdClass::Control,
        _ => PdClass::Data,
    };
    PdKind::of(class, (head & 0b1_1111) as u8)
}

/// The class of `message`, and the fact that tells why.
fn class_of(message: &PdMessageOwned) -> (u8, Option<&'static str>) {
    if matches!(message.body, PdBodyOwned::Unreadable { .. }) {
        return (MESSAGE_TROUBLE, Some("trouble"));
    }
    if matches!(message.receipt, PdReceipt::Missing | PdReceipt::NotSent) {
        return (MESSAGE_TROUBLE, Some("receipt"));
    }
    match message.kind {
        PdKind::HardReset | PdKind::CableReset | PdKind::SoftReset => (MESSAGE_RESET, None),
        _ => (MESSAGE_USUAL, None),
    }
}

impl Describe for MessageDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: PD_MESSAGE_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "USB PD messages",
            hover: "Each USB Power Delivery message on the connector: offers, requests, answers and resets.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let message = PdMessageOwned::from_ww_bytes_owned(payload).ok()?;
        let (class, why) = class_of(&message);
        let mut told = Description::new(message.line(), message.kind.name().to_owned(), class).trouble(class == MESSAGE_TROUBLE);
        for (name, text) in message.facts() {
            let row = told.row(name, text.clone());
            if why == Some(name) {
                row.mark();
            }
            told.text(name, text);
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::Describers;
    use sw_items::pd::{PdDirection, PdPort, PdTrouble};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::Nanos;

    fn told(kind: PdKind, receipt: PdReceipt, body: PdBodyOwned) -> Description {
        let message = PdMessageOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            port: PdPort::Plug,
            direction: PdDirection::Received,
            packet: None,
            kind,
            header: None,
            receipt,
            body,
            bytes: MaxLen::new(vec![0x43, 0x00]).expect("short"),
        };
        let payload = message.to_ww_bytes_owned().expect("the message encodes");
        MessageDescriber.describe(&payload, 0, 3).expect("a message")
    }

    /// The names of the rows that tell the class.
    fn marked(told: &Description) -> Vec<&str> {
        told.rows().iter().filter(|row| row.marked).map(|row| &*row.name).collect()
    }

    #[test]
    fn a_message_is_told_by_its_line_and_its_facts() {
        let accept = told(PdKind::Accept, PdReceipt::Came { after: Nanos::new(200_000) }, PdBodyOwned::Nothing);
        assert_eq!((accept.line.as_str(), accept.short.as_str(), accept.class), ("Accept", "Accept", MESSAGE_USUAL));
        let rows: Vec<_> = accept.rows().iter().map(|row| (&*row.name, row.text.as_str())).collect();
        assert_eq!(rows, [("way", "heard on the plug"), ("receipt", "came 200 µs later"), ("bytes", "43 00")]);
        let fields: Vec<_> = accept.fields().iter().map(|field| &*field.name).collect();
        assert_eq!(fields, ["way", "receipt", "bytes"]);
        assert_eq!(marked(&accept), [] as [&str; 0]);
    }

    #[test]
    fn bytes_on_the_wire_have_the_names_of_the_messages() {
        let names = [&[0xa1, 0x11][..], &[0x82, 0x10], &[0xa3, 0x03], &[0x01, 0x80], &[0xa1]].map(|bytes| kind_of(bytes).name());
        let extended = "Source Capabilities Extended";
        assert_eq!(names, ["Source Capabilities", "Request", "Accept", extended, "Unreadable frame"]);
    }

    #[test]
    fn trouble_marks_the_fact_that_tells_why() {
        let lost = told(PdKind::Accept, PdReceipt::Missing, PdBodyOwned::Nothing);
        assert_eq!((lost.class, marked(&lost)), (MESSAGE_TROUBLE, vec!["receipt"]));
        let broken = PdBodyOwned::Unreadable { trouble: PdTrouble::Broken };
        let broken = told(PdKind::Unread, PdReceipt::NotExpected, broken);
        assert_eq!((broken.class, marked(&broken)), (MESSAGE_TROUBLE, vec!["trouble"]));
        let reset = told(PdKind::HardReset, PdReceipt::NotExpected, PdBodyOwned::Nothing);
        assert_eq!(reset.class, MESSAGE_RESET);
        assert_eq!([&lost, &broken, &reset].map(|told| told.is_trouble()), [true, true, false], "a reset is asked for");
    }

    #[test]
    fn bytes_that_are_no_message_are_told_as_none() {
        assert!(MessageDescriber.describe(&[0xff], 0, 3).is_none());
    }

    #[test]
    fn the_app_finds_it() {
        let mut all = Describers::default();
        all.register_linked();
        assert!(all.of(ITEMS_CRATE, PD_MESSAGE_PATH).is_some());
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let broken = PdBodyOwned::Unreadable { trouble: PdTrouble::Broken };
        let told = told(PdKind::Accept, PdReceipt::Missing, broken);
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}

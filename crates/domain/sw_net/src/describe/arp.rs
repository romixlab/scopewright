//! An ARP packet.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ARP_PATH, Arp, ITEMS_CRATE};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// The operation that asks for a MAC address.
const REQUEST: u16 = 1;
/// The operation that answers with one.
const REPLY: u16 = 2;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: ARP_PATH,
    holds: Holds {
        text: "ARP packets",
        hover: "Who asks for the MAC address of an IPv4 address, and who answers.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::integer("operation", ""),
        FieldDef::text("sender mac"),
        FieldDef::text("sender ip"),
        FieldDef::text("target mac"),
        FieldDef::text("target ip"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("operation", "What it does: 1 asks, 2 answers."),
        ("sender mac", "The MAC address of who sent it: in an answer, the one asked for."),
        ("sender ip", "The IPv4 address of who sent it."),
        ("target mac", "The MAC address of whom it is for; in a question not known yet, mostly zeros."),
        ("target ip", "The IPv4 address of whom it is for: in a question, the one asked about."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let packet = Arp::from_ww_bytes(payload).ok()?;
    let (sender, target) = (packet.sender_ip, packet.target_ip);
    let line = match packet.operation {
        REQUEST => format!("who has {target}? tell {sender}"),
        REPLY => format!("{sender} is at {}", packet.sender_mac),
        operation => format!("operation {operation}, {sender} > {target}"),
    };
    let fields = vec![
        ("frame", integer(packet.frame.get(), "")),
        ("operation", integer(packet.operation.into(), "")),
        ("sender mac", FieldValue::Text(packet.sender_mac.to_string())),
        ("sender ip", FieldValue::Text(sender.to_string())),
        ("target mac", FieldValue::Text(packet.target_mac.to_string())),
        ("target ip", FieldValue::Text(target.to_string())),
    ];
    Some(described((line, "ARP".to_owned(), WELL), "ARP packet", fields))
}

#[cfg(test)]
mod tests {
    use super::{TOLD, tell};
    use sw_net_items::{Arp, FrameNumber, Ipv4Address, MacAddress};
    use ww_api::prelude::SerializeShrinkWrap as _;

    /// The line of `operation` that 192.0.2.`from` sends to 192.0.2.`to`.
    fn line(operation: u16, from: u8, to: u8) -> String {
        let packet = Arp {
            frame: FrameNumber::try_new(7).expect("from 1"),
            operation,
            sender_mac: MacAddress([2, 0, 0, 0, 0, from]),
            sender_ip: Ipv4Address([192, 0, 2, from]),
            target_mac: MacAddress([2, 0, 0, 0, 0, to]),
            target_ip: Ipv4Address([192, 0, 2, to]),
        };
        let mut buffer = [0; 64];
        let told = tell(packet.to_ww_bytes(&mut buffer).expect("a packet")).expect("a packet");
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
        told.line
    }

    #[test]
    fn a_question_an_answer_and_another_operation_are_told() {
        assert_eq!(line(1, 1, 2), "who has 192.0.2.2? tell 192.0.2.1");
        assert_eq!(line(2, 2, 1), "192.0.2.2 is at 02:00:00:00:00:02");
        assert_eq!(line(8, 1, 2), "operation 8, 192.0.2.1 > 192.0.2.2");
    }
}

//! The header of an IPv6 packet.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{IPV6_PATH, ITEMS_CRATE, Ipv6};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: IPV6_PATH,
    holds: Holds {
        text: "IPv6 headers",
        hover: "The IPv6 header of each packet that has one.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("source"),
        FieldDef::text("destination"),
        FieldDef::integer("protocol", ""),
        FieldDef::integer("hop limit", ""),
        FieldDef::integer("payload length", "B"),
        FieldDef::integer("flow label", ""),
        FieldDef::integer("fragment offset", "B"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("source", "Who sent the packet."),
        ("destination", "Whom the packet is for."),
        (
            "protocol",
            "What it carries after its extension headers, by its number: 6 is TCP, 17 is UDP, 58 is ICMPv6.",
        ),
        ("hop limit", "The routers it may still pass."),
        ("payload length", "How long it says all is that follows its header of 40 bytes."),
        ("flow label", "The number that packets handled alike share; 0 for none."),
        ("fragment offset", "Where this fragment begins in the whole packet."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let header = Ipv6::from_ww_bytes(payload).ok()?;
    let protocol = header.protocol.map_or_else(String::new, |protocol| format!(", protocol {protocol}"));
    let line = format!("{} > {}{protocol}", header.source, header.destination);
    let mut fields = vec![
        ("frame", integer(header.frame.get(), "")),
        ("source", FieldValue::Text(header.source.to_string())),
        ("destination", FieldValue::Text(header.destination.to_string())),
    ];
    fields.extend(header.protocol.map(|protocol| ("protocol", integer(protocol.into(), ""))));
    fields.push(("hop limit", integer(header.hop_limit.into(), "")));
    fields.push(("payload length", integer(header.payload_length.get().into(), "B")));
    fields.push(("flow label", integer(header.flow_label.into(), "")));
    fields.extend(header.fragment_offset.map(|offset| ("fragment offset", integer(offset.get().into(), "B"))));
    Some(described((line, "IPv6".to_owned(), WELL), "IPv6 header", fields))
}

#[cfg(test)]
mod tests {
    use super::{TOLD, tell};
    use sw_net_items::{FrameNumber, Ipv6, Ipv6Address};
    use ww_api::prelude::SerializeShrinkWrap as _;
    use ww_si::Bytes;

    #[test]
    fn a_header_is_told_with_what_its_extensions_say() {
        let mut source = [0; 16];
        source[15] = 1;
        let whole = Ipv6 {
            frame: FrameNumber::try_new(7).expect("from 1"),
            source: Ipv6Address(source),
            destination: Ipv6Address([0; 16]),
            protocol: Some(58),
            hop_limit: 64,
            payload_length: Bytes::new(12),
            flow_label: 0,
            fragment_offset: None,
        };
        let mut buffer = [0; 128];
        let told = tell(whole.to_ww_bytes(&mut buffer).expect("a header")).expect("told");
        assert_eq!(told.line, "::1 > ::, protocol 58");
        assert!(!told.fields().iter().any(|field| field.name == "fragment offset"));

        let fragment = Ipv6 { protocol: None, fragment_offset: Some(Bytes::new(1448)), ..whole };
        let mut buffer = [0; 128];
        let told = tell(fragment.to_ww_bytes(&mut buffer).expect("a header")).expect("told");
        assert_eq!(told.line, "::1 > ::");
        let is_told = |name: &str| told.fields().iter().any(|field| field.name == name);
        assert_eq!((is_told("protocol"), is_told("fragment offset")), (false, true));
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
    }
}

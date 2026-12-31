//! The header of a TCP segment.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ITEMS_CRATE, TCP_PATH, Tcp, TcpFlags};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: TCP_PATH,
    holds: Holds { text: "TCP headers", hover: "The TCP header of each segment." },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::integer("stream", ""),
        FieldDef::integer("source port", ""),
        FieldDef::integer("destination port", ""),
        FieldDef::text("flags"),
        FieldDef::integer("sequence", ""),
        FieldDef::integer("acknowledgement", ""),
        FieldDef::integer("window", ""),
        FieldDef::integer("length", "B"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("stream", "The number of its connection among those of TCP, from 0."),
        ("source port", "The port of who sent it."),
        ("destination port", "The port of whom it is for."),
        ("flags", "What it does to the connection: SYN opens it, FIN ends one way, RST breaks it off."),
        ("sequence", "The number of its first byte of data, as on the wire."),
        ("acknowledgement", "The next byte its sender waits for, as on the wire; left out without ACK."),
        ("window", "What its sender still has room for, as on the wire: not scaled."),
        ("length", "Its data, without the header."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let header = Tcp::from_ww_bytes(payload).ok()?;
    let data = header.length.get();
    let line = format!("{} > {} [{}], {data} B", header.source_port, header.destination_port, header.flags);
    let mut fields = vec![("frame", integer(header.frame.get(), ""))];
    fields.extend(header.stream.map(|stream| ("stream", integer(stream.get().into(), ""))));
    fields.push(("source port", integer(header.source_port.into(), "")));
    fields.push(("destination port", integer(header.destination_port.into(), "")));
    fields.push(("flags", FieldValue::Text(header.flags.to_string())));
    fields.push(("sequence", integer(header.sequence.into(), "")));
    if header.flags.has(TcpFlags::ACK) {
        fields.push(("acknowledgement", integer(header.acknowledgement.into(), "")));
    }
    fields.push(("window", integer(header.window.into(), "")));
    fields.push(("length", integer(data.into(), "B")));
    Some(described((line, "TCP".to_owned(), WELL), "TCP header", fields))
}

#[cfg(test)]
mod tests {
    use super::{TOLD, integer};
    use sw_net_items::{FrameNumber, Tcp, TcpFlags};
    use ww_api::prelude::SerializeShrinkWrap as _;
    use ww_si::{Bytes, Index};

    #[test]
    fn a_segment_is_told_by_its_ports_flags_and_data() {
        let answer = Tcp {
            frame: FrameNumber::try_new(2).expect("from 1"),
            stream: Some(Index::new(0)),
            source_port: 443,
            destination_port: 50_000,
            sequence: 7,
            acknowledgement: 1_001,
            flags: TcpFlags(0x12),
            window: 65_535,
            length: Bytes::new(0),
        };
        let mut buffer = [0; 64];
        let told = (TOLD.tell)(answer.to_ww_bytes(&mut buffer).expect("a header")).expect("a header");
        assert_eq!(told.line, "443 > 50000 [SYN, ACK], 0 B");
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
        let acknowledged = told.fields().iter().find(|field| field.name == "acknowledgement").expect("told");
        assert_eq!(acknowledged.value, integer(1_001, ""));
        let request = Tcp { flags: TcpFlags::SYN, ..answer };
        let mut buffer = [0; 64];
        let told = (TOLD.tell)(request.to_ww_bytes(&mut buffer).expect("a header")).expect("a header");
        assert!(!told.fields().iter().any(|field| field.name == "acknowledgement"), "it counts with ACK alone");
    }
}

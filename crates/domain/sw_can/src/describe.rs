//! A received CAN frame as a person and an agent read it (CAN-2, AI-20): its identifier and data in hex, its class by
//! kind. Its fields are its identifier, whether that is extended, its length, its data and its kind, so a filter, the
//! event table and the histogram name them.

use core::fmt::Write as _;
use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, RxFrameOwned};

/// The crate that defines a received frame.
pub const FRAME_CRATE: &str = "ww_can_bus";
/// A received frame's type in [FRAME_CRATE].
pub const FRAME_PATH: &str = "RxFrame";

/// Class of a classic data frame.
pub const FRAME_DATA: u8 = 0;
/// Class of a remote frame.
pub const FRAME_REMOTE: u8 = 1;
/// Class of a CAN FD frame.
pub const FRAME_FD: u8 = 2;

/// The field of a frame's identifier: what a filter of an ID range reads.
pub const ID_FIELD: &str = "id";

/// The fields of a frame.
const FIELDS: &[FieldDef] = &[
    FieldDef::integer(ID_FIELD, ""),
    FieldDef::flag("extended"),
    FieldDef::integer("length", "B"),
    FieldDef::bytes("data"),
    FieldDef::text("kind"),
];

/// Tells an [RxFrameOwned] in shrink_wrap bytes, as a bus's frame track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameDescriber;

impl Describe for FrameDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: FRAME_CRATE, path: FRAME_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "CAN frames",
            hover: "Each frame received from the bus, with its identifier, length and data.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let received = RxFrameOwned::from_ww_bytes_owned(payload).ok()?;
        let frame = &received.frame;
        let id = id_text(frame.id);
        let data = hex(&frame.data);
        let (kind, class) = kind(frame.kind);
        let line = match frame.kind {
            FrameKind::Remote { len } => format!("{id} remote {}", len.value()),
            _ if data.is_empty() => id.clone(),
            _ => format!("{id} {data}"),
        };
        let mut told = Description::new(line, id.clone(), class).titled(id.clone()).like(id.clone());
        told.row(ID_FIELD, id).in_title();
        if !data.is_empty() {
            told.row("data", data.clone()).main();
        }
        let format = told.row("format", format_text(frame.id, frame.kind));
        if class != FRAME_DATA {
            format.mark();
        }
        let length = match frame.kind {
            FrameKind::Remote { len } => usize::from(len.value()),
            _ => frame.data.len(),
        };
        if let Some(filter) = received.filter {
            told.row("filter", filter.get().0.to_string());
        }
        told.field(ID_FIELD, FieldValue::Integer { value: i64::from(frame.id.raw()), unit: "".into() });
        told.field("extended", FieldValue::Flag(frame.id.is_extended()));
        if let Ok(value) = i64::try_from(length) {
            told.measured("length", FieldValue::Integer { value, unit: "B".into() }, Decimals::Places(0)).key();
        }
        told.text("data", data);
        told.text("kind", kind.to_owned());
        Some(told)
    }
}

/// An identifier in hex, 3 digits when standard and 8 when extended: `0x123`, `0x18FF0001`.
#[must_use]
pub fn id_text(id: CanId) -> String {
    match id {
        CanId::Standard(id) => format!("0x{:03X}", id.value()),
        CanId::Extended(id) => format!("0x{:08X}", id.value()),
    }
}

/// What sets a frame's form apart, its identifier's length first: `standard`, `extended, FD, fast data`.
fn format_text(id: CanId, kind: FrameKind) -> String {
    let length = if id.is_extended() { "extended" } else { "standard" };
    let form = match kind {
        FrameKind::Data => "",
        FrameKind::DataLongDlc { .. } => ", DLC above 8",
        FrameKind::Remote { .. } => ", remote",
        FrameKind::Fd { brs: true, .. } => ", FD, fast data",
        FrameKind::Fd { brs: false, .. } => ", FD",
    };
    format!("{length}{form}")
}

/// The name of a frame's kind, as its field `kind` has it: `data`, `remote`, `FD`.
#[must_use]
pub fn kind_text(of: FrameKind) -> &'static str {
    kind(of).0
}

/// The name of a frame's kind and its class.
fn kind(kind: FrameKind) -> (&'static str, u8) {
    match kind {
        FrameKind::Data => ("data", FRAME_DATA),
        FrameKind::DataLongDlc { .. } => ("data, DLC above 8", FRAME_DATA),
        FrameKind::Remote { .. } => ("remote", FRAME_REMOTE),
        FrameKind::Fd { brs: true, .. } => ("FD, bit rate switched", FRAME_FD),
        FrameKind::Fd { brs: false, .. } => ("FD", FRAME_FD),
    }
}

/// Bytes in hex, a space between two: `01 A2 FF`.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (at, byte) in bytes.iter().enumerate() {
        let gap = if at == 0 { "" } else { " " };
        // Writing to a String does not fail.
        let _written = write!(out, "{gap}{byte:02X}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::{Place, Tone};
    use ww_api::prelude::{MaxLen, U4, U11, U29};
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_can_bus::FrameOwned;

    fn payload(id: CanId, kind: FrameKind, data: &[u8]) -> Vec<u8> {
        let frame = FrameOwned {
            id,
            kind,
            data: MaxLen::new(data.to_vec()).expect("at most 64 bytes"),
        };
        RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes")
    }

    fn told(payload: &[u8]) -> Description {
        FrameDescriber.describe(payload, 0, 3).expect("a frame")
    }

    fn standard(id: u16) -> CanId {
        CanId::Standard(U11::new(id).expect("11 bits"))
    }

    #[test]
    fn a_frame_is_told_by_its_identifier_and_data_and_classed_by_its_kind() {
        let data = told(&payload(standard(0x123), FrameKind::Data, &[0x01, 0xA2, 0xFF]));
        assert_eq!((data.line.as_str(), data.short.as_str(), data.class), ("0x123 01 A2 FF", "0x123", FRAME_DATA));
        let remote = told(&payload(standard(0x7), FrameKind::Remote { len: U4::new(4).expect("4 bits") }, &[]));
        assert_eq!((remote.line.as_str(), remote.class), ("0x007 remote 4", FRAME_REMOTE));
        let extended = CanId::Extended(U29::new(0x18FF_0001).expect("29 bits"));
        let fd = told(&payload(extended, FrameKind::Fd { brs: true, esi: false }, &[0; 12]));
        assert_eq!((fd.short.as_str(), fd.class), ("0x18FF0001", FRAME_FD));
    }

    #[test]
    fn its_details_say_each_fact_once() {
        let extended = CanId::Extended(U29::new(0x18FF_0001).expect("29 bits"));
        let fd = told(&payload(extended, FrameKind::Fd { brs: true, esi: false }, &[1, 2]));
        assert_eq!(fd.title.as_deref(), Some("0x18FF0001"));
        let rows: Vec<_> = fd.rows().iter().map(|row| (&*row.name, row.text.as_str(), row.place, row.marked)).collect();
        let expected = [
            ("id", "0x18FF0001", Place::Title, false),
            ("data", "01 02", Place::Main, false),
            ("format", "extended, FD, fast data", Place::Rest, true),
            ("length", "2", Place::Key(Tone::Plain), false),
        ];
        assert_eq!(rows, expected);
        let plain = told(&payload(standard(0x7), FrameKind::Data, &[1]));
        assert!(plain.rows().iter().any(|row| row.text == "standard" && !row.marked), "{plain:?}");
    }

    #[test]
    fn its_fields_name_the_identifier_a_filter_reads() {
        let told = told(&payload(standard(0x10F), FrameKind::Data, &[1, 2]));
        let id = told.fields().iter().find(|field| field.name == ID_FIELD).expect("an id field");
        assert_eq!(id.value, FieldValue::Integer { value: 0x10F, unit: "".into() });
        assert!(FrameDescriber.describe(&[0xFF; 3], 0, 3).is_none(), "bytes that are no frame tell nothing");
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = told(&payload(standard(0x123), FrameKind::Data, &[0x01, 0xA2, 0xFF]));
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}

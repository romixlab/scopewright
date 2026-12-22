//! A received CAN frame as a person and an agent read it (CAN-2, AI-20): its identifier and data in hex, its class by
//! kind. Its fields are its identifier, whether that is extended, its length, its data and its kind, so a filter, the
//! event table and the histogram name them.

use core::fmt::Write as _;
use sw_describe::{Describe, Description, FieldValue, Holds, ItemKind};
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

/// Tells an [RxFrameOwned] in shrink_wrap bytes, as a bus's frame track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameDescriber;

impl Describe for FrameDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: FRAME_CRATE, path: FRAME_PATH }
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
        let mut told = Description::new(line, id.clone(), class);
        told.row(ID_FIELD, id);
        told.row(
            "format",
            if frame.id.is_extended() {
                "extended, 29 bits"
            } else {
                "standard, 11 bits"
            }
            .to_owned(),
        );
        let marked = told.row("kind", kind.to_owned());
        if class != FRAME_DATA {
            marked.mark();
        }
        let length = match frame.kind {
            FrameKind::Remote { len } => usize::from(len.value()),
            _ => frame.data.len(),
        };
        told.row("length", length.to_string()).unit("B");
        if !data.is_empty() {
            told.row("data", data.clone());
        }
        if let Some(filter) = received.filter {
            told.row("filter", filter.get().0.to_string());
        }
        told.field(ID_FIELD, FieldValue::Integer { value: i64::from(frame.id.raw()), unit: "" });
        told.field("extended", FieldValue::Flag(frame.id.is_extended()));
        if let Ok(value) = i64::try_from(length) {
            told.field("length", FieldValue::Integer { value, unit: "B" });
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
    fn its_fields_name_the_identifier_a_filter_reads() {
        let told = told(&payload(standard(0x10F), FrameKind::Data, &[1, 2]));
        let id = told.fields().iter().find(|field| field.name == ID_FIELD).expect("an id field");
        assert_eq!(id.value, FieldValue::Integer { value: 0x10F, unit: "" });
        assert!(FrameDescriber.describe(&[0xFF; 3], 0, 3).is_none(), "bytes that are no frame tell nothing");
    }
}

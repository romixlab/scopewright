//! A chunk of a UART's `rx` track as a person and an agent read it (UART-2, AI-20): its bytes as text, its class by
//! line errors, whether its end was measured. Its fields are its text, its length and its line errors.

use crate::chunks::{errors, text};
use sw_capture::END_ESTIMATED;
use sw_describe::{Describe, Description, FieldValue, Holds, ItemKind};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_uart::RxChunkOwned;

/// The crate that defines a received chunk.
pub const CHUNK_CRATE: &str = "ww_uart";
/// A received chunk's type in [CHUNK_CRATE].
pub const CHUNK_PATH: &str = "RxChunk";

/// Class of a chunk received without line errors.
pub const CHUNK_CLEAN: u8 = 0;
/// Class of a chunk with a parity, framing, overrun or break error.
pub const CHUNK_ERRORS: u8 = 1;

/// The field of a chunk's length.
const LENGTH: &str = "bytes";

/// Tells an [RxChunkOwned] in shrink_wrap bytes, as a port's `rx` track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChunkDescriber;

impl Describe for ChunkDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: CHUNK_CRATE, path: CHUNK_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "UART bytes",
            hover: "What the UART received, in the chunks the device sent.",
        })
    }

    fn describe(&self, payload: &[u8], flags: u32, _digits: u8) -> Option<Description> {
        let chunk = RxChunkOwned::from_ww_bytes_owned(payload).ok()?;
        let errors = chunk.flags.as_ref().map(errors).unwrap_or_default();
        let class = if errors.is_empty() { CHUNK_CLEAN } else { CHUNK_ERRORS };
        let shown = text(&chunk.bytes);
        let length = chunk.bytes.len();
        let mut told = Description::new(shown.clone(), format!("{length} B"), class);
        told.row("length", length.to_string()).unit("B");
        let end = if flags & END_ESTIMATED == 0 {
            "measured by the device"
        } else {
            "estimated: the device did not measure it, so the bytes are counted a character apart on the line set"
        };
        told.row("end", end.to_owned());
        if !errors.is_empty() {
            told.row("line errors", errors.join(", ")).mark();
        }
        told.text("text", shown);
        if let Ok(value) = i64::try_from(length) {
            told.field(LENGTH, FieldValue::Integer { value, unit: "B" });
        }
        told.text("line errors", errors.join(", "));
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_uart::RxFlags;

    fn payload(bytes: &[u8], flags: Option<RxFlags>) -> Vec<u8> {
        let chunk = RxChunkOwned {
            end: None,
            flags,
            bytes: MaxLen::new(bytes.to_vec()).expect("short"),
        };
        chunk.to_ww_bytes_owned().expect("the chunk encodes")
    }

    fn told(payload: &[u8], flags: u32) -> Description {
        ChunkDescriber.describe(payload, flags, 3).expect("a chunk")
    }

    #[test]
    fn a_chunk_is_told_by_its_text_and_classed_by_its_errors() {
        let clean = told(&payload(b"ok\r\n", None), 0);
        assert_eq!((clean.line.as_str(), clean.short.as_str()), ("ok\\r\\n", "4 B"), "its text, then its length");
        assert_eq!(clean.class, CHUNK_CLEAN);
        let flags = RxFlags {
            parity_error: true,
            framing_error: false,
            overrun: false,
            break_detected: false,
        };
        assert_eq!(told(&payload(b"x", Some(flags)), 0).class, CHUNK_ERRORS);
        assert!(ChunkDescriber.describe(&[0xff], 0, 3).is_none(), "a payload that is no chunk is told as none");
    }

    #[test]
    fn its_rows_say_whether_the_end_was_measured() {
        let flags = RxFlags {
            parity_error: false,
            framing_error: true,
            overrun: true,
            break_detected: false,
        };
        let chunk = payload(b"hi", Some(flags));
        let row = |flags: u32, name: &str| {
            let told = told(&chunk, flags);
            told.rows().iter().find(|row| row.name == name).map(|row| row.text.clone())
        };
        assert_eq!(row(0, "end").as_deref(), Some("measured by the device"));
        assert!(row(END_ESTIMATED, "end").is_some_and(|end| end.starts_with("estimated")));
        assert_eq!(row(0, "line errors").as_deref(), Some("framing, overrun"));
    }

    #[test]
    fn its_fields_are_its_text_length_and_errors() {
        let clean = told(&payload(b"ok\r\n", None), 0);
        let names: Vec<_> = clean.fields().iter().map(|field| field.name).collect();
        assert_eq!(names, ["text", "bytes", "line errors"]);
        assert_eq!(clean.numbers().collect::<Vec<_>>(), [("bytes", 4.0, "B")]);
    }
}

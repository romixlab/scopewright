//! A chunk of a UART's `rx` track as a person and an agent read it (UART-2, AI-20): its bytes as text, its class by
//! line errors, and whether its end is estimated. Its fields are its text, its length and its line errors.

use crate::chunks::{errors, text};
use sw_capture::END_ESTIMATED;
use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind, starts};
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

/// The fields of a chunk.
const FIELDS: &[FieldDef] = &[
    FieldDef::text("text"),
    FieldDef::integer(LENGTH, "B"),
    FieldDef::text("line errors"),
];

/// Tells an [RxChunkOwned] in shrink_wrap bytes, as a port's `rx` track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChunkDescriber;

impl Describe for ChunkDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: CHUNK_CRATE, path: CHUNK_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn shortened(&self, payload: &[u8]) -> Vec<String> {
        let Ok(chunk) = RxChunkOwned::from_ww_bytes_owned(payload) else {
            return Vec::new();
        };
        let bytes: &[u8] = &chunk.bytes;
        // cut between two bytes, so an escape stays whole
        starts(bytes).map(|start| format!("{}…", text(start))).collect()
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
        let mut told = Description::new(shown.clone(), format!("{length} B"), class).like("chunk".to_owned());
        told = told.trouble(!errors.is_empty());
        if !errors.is_empty() {
            told.row("line errors", errors.join(", ")).mark().main();
        }
        if flags & END_ESTIMATED != 0 {
            told.row("end", "estimated".to_owned()).main();
        }
        told.text("text", shown);
        if let Ok(value) = i64::try_from(length) {
            told.measured(LENGTH, FieldValue::Integer { value, unit: "B".into() }, Decimals::Places(0)).key();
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
    fn a_chunk_keeps_as_much_of_its_text_as_fits() {
        let cut = ChunkDescriber.shortened(&payload(b"ok\r\n", None));
        assert_eq!(cut, ["ok\\r…", "ok…", "o…"], "no escape is cut in two");
        assert!(ChunkDescriber.shortened(&payload(b"x", None)).is_empty(), "a letter is its own shortest label");
        assert!(ChunkDescriber.shortened(&[0xff]).is_empty(), "a payload that is no chunk has no label");
    }

    #[test]
    fn its_rows_say_its_length_its_errors_and_an_estimated_end() {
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
        assert_eq!(row(0, "end"), None, "an end the device measured needs no word");
        assert_eq!(row(END_ESTIMATED, "end").as_deref(), Some("estimated"));
        assert_eq!(row(0, "bytes").as_deref(), Some("2"));
        assert_eq!(row(0, "line errors").as_deref(), Some("framing, overrun"));
        assert!(told(&chunk, 0).is_trouble(), "a keep rule keeps the data around it");
        assert!(!told(&payload(b"hi", None), 0).is_trouble());
    }

    #[test]
    fn its_fields_are_its_text_length_and_errors() {
        let clean = told(&payload(b"ok\r\n", None), 0);
        let names: Vec<_> = clean.fields().iter().map(|field| &*field.name).collect();
        assert_eq!(names, ["text", "bytes", "line errors"]);
        assert_eq!(clean.numbers().collect::<Vec<_>>(), [("bytes", 4.0, "B")]);
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = told(&payload(b"ok", None), 0);
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}

//! How the timeline writes a chunk of a UART's `rx` track (UART-2): its bytes as text, its colour by line errors, its
//! tooltip, which says when the chunk's end was estimated. Its cells are its text, its length and its line errors, for
//! the event table (TL-18); its number is its length, for the histogram (TL-19).

use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Cells, Decoder, NumberField, Tooltip};
use sw_capture::END_ESTIMATED;
use sw_uart::chunks::{errors, text};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_uart::RxChunkOwned;

/// The crate that defines a received chunk.
pub(crate) const CHUNK_CRATE: &str = "ww_uart";
/// A received chunk's type in [CHUNK_CRATE].
pub(crate) const CHUNK_PATH: &str = "RxChunk";

/// The path of a chunk's length among its numbers.
const LENGTH: &str = "bytes";

/// Colour category of a chunk received without line errors.
const CHUNK_CLEAN: u8 = 0;
/// Colour category of a chunk with a parity, framing, overrun or break error.
const CHUNK_ERRORS: u8 = 1;

/// Reads a chunk's payload: an [RxChunkOwned] in shrink_wrap bytes, as the port's `rx` track stores it.
pub(crate) struct RxChunkDecoder;

fn chunk_of(payload: &[u8]) -> Option<RxChunkOwned> {
    RxChunkOwned::from_ww_bytes_owned(payload).ok()
}

/// The line errors of `chunk` by name; empty for a clean chunk.
fn errors_of(chunk: &RxChunkOwned) -> Vec<&'static str> {
    chunk.flags.as_ref().map(errors).unwrap_or_default()
}

fn category_of(chunk: &RxChunkOwned) -> u8 {
    if errors_of(chunk).is_empty() { CHUNK_CLEAN } else { CHUNK_ERRORS }
}

impl Decoder for RxChunkDecoder {
    fn labels(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Texts) {
        let Some(chunk) = chunk_of(payload) else { return };
        out.list_str(&text(&chunk.bytes));
        out.list_str(&format!("{} B", chunk.bytes.len()));
    }

    fn category(&self, payload: &[u8], _flags: u32) -> Option<u8> {
        chunk_of(payload).map(|chunk| category_of(&chunk))
    }

    fn tooltip(&self, payload: &[u8], flags: u32, _digits: u8, out: &mut Tooltip) {
        let Some(chunk) = chunk_of(payload) else { return };
        let mark = Mark::Category(category_of(&chunk));
        out.title(format_args!("UART rx, {} bytes", chunk.bytes.len()), mark);
        out.row("bytes", format_args!("{}", text(&chunk.bytes)));
        let end = if flags & END_ESTIMATED == 0 {
            "measured by the device"
        } else {
            "estimated: the device did not measure it, so the bytes are counted a character apart on the line set"
        };
        out.row("end", format_args!("{end}"));
        let errors = errors_of(&chunk);
        if !errors.is_empty() {
            out.row("line errors", format_args!("{}", errors.join(", "))).mark(mark);
        }
    }

    fn cells(&self, payload: &[u8], _flags: u32, out: &mut Cells) -> bool {
        let Some(chunk) = chunk_of(payload) else { return false };
        out.text("text", format_args!("{}", text(&chunk.bytes)));
        if let Ok(length) = i64::try_from(chunk.bytes.len()) {
            out.int(LENGTH, length);
        }
        out.text("line errors", format_args!("{}", errors_of(&chunk).join(", ")));
        true
    }

    fn numbers(&self, payload: &[u8], _flags: u32, out: &mut Vec<NumberField>) {
        if chunk_of(payload).is_some() {
            out.push(NumberField::with_unit(LENGTH, "B"));
        }
    }

    fn number(&self, payload: &[u8], _flags: u32, path: &str) -> Option<f64> {
        let chunk = chunk_of(payload).filter(|_| path == LENGTH)?;
        u32::try_from(chunk.bytes.len()).ok().map(f64::from)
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

    fn labels(payload: &[u8]) -> Vec<String> {
        let mut texts = Texts::default();
        let start = texts.list_start();
        RxChunkDecoder.labels(payload, 0, 3, &mut texts);
        texts.list(texts.list_since(start)).map(str::to_owned).collect()
    }

    #[test]
    fn a_chunk_is_labelled_by_its_text_and_coloured_by_its_errors() {
        let clean = payload(b"ok\r\n", None);
        assert_eq!(labels(&clean), ["ok\\r\\n", "4 B"], "its text, then its length for a narrow span");
        assert_eq!(RxChunkDecoder.category(&clean, 0), Some(CHUNK_CLEAN));
        let flags = RxFlags {
            parity_error: true,
            framing_error: false,
            overrun: false,
            break_detected: false,
        };
        assert_eq!(RxChunkDecoder.category(&payload(b"x", Some(flags)), 0), Some(CHUNK_ERRORS));
        assert!(labels(&[0xff]).is_empty(), "a payload that is no chunk draws no label");
    }

    /// The tooltip rows of a chunk with `flags`, by name.
    fn rows(payload: &[u8], flags: u32) -> Vec<(String, String)> {
        let mut tooltip = Tooltip::default();
        tooltip.item(0);
        RxChunkDecoder.tooltip(payload, flags, 3, &mut tooltip);
        let item = tooltip.items().next().expect("one item");
        item.lines().map(|(name, value)| (name.to_owned(), value.to_owned())).collect()
    }

    #[test]
    fn the_tooltip_says_whether_the_end_was_measured() {
        let flags = RxFlags {
            parity_error: false,
            framing_error: true,
            overrun: true,
            break_detected: false,
        };
        let chunk = payload(b"hi", Some(flags));
        let end = |rows: Vec<(String, String)>| rows.into_iter().find(|(name, _)| name == "end").map(|(_, end)| end);
        assert_eq!(end(rows(&chunk, 0)).as_deref(), Some("measured by the device"));
        assert!(end(rows(&chunk, END_ESTIMATED)).is_some_and(|end| end.starts_with("estimated")));
        let errors = rows(&chunk, 0).into_iter().find(|(name, _)| name == "line errors").map(|(_, errors)| errors);
        assert_eq!(errors.as_deref(), Some("framing, overrun"));
    }

    #[test]
    fn its_cells_are_its_text_length_and_errors_and_its_number_its_length() {
        let mut cells = Cells::default();
        assert!(RxChunkDecoder.cells(&payload(b"ok\r\n", None), 0, &mut cells), "a chunk fills its cells");
        let names: Vec<_> = cells.iter().map(|cell| cell.name.to_owned()).collect();
        assert_eq!(names, ["text", "bytes", "line errors"]);
        let mut numbers = Vec::new();
        RxChunkDecoder.numbers(&payload(b"ok", None), 0, &mut numbers);
        assert_eq!(numbers, [NumberField::with_unit("bytes", "B")]);
        assert_eq!(RxChunkDecoder.number(&payload(b"ok", None), 0, "bytes"), Some(2.0));
        assert_eq!(RxChunkDecoder.number(&payload(b"ok", None), 0, "text"), None);
    }
}

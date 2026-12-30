//! The frame in the send bar, as the person types it.

use ww_can_bus::{CanId, FrameOwned};

/// Longest text of the data looked at: 64 bytes with a space after each.
const DATA_TEXT_MAX: usize = 256;

/// The texts of the send bar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    /// The identifier in hex.
    pub(crate) id: String,
    /// Whether it is a 29-bit one.
    pub(crate) is_extended: bool,
    /// The data in hex, with spaces or without.
    pub(crate) data: String,
}

impl Draft {
    /// The frame it gives.
    ///
    /// # Errors
    ///
    /// What is wrong with the texts, for the person.
    pub(crate) fn frame(&self) -> Result<FrameOwned, String> {
        let id = self.id.trim().trim_start_matches("0x");
        let number = u32::from_str_radix(id, 16).map_err(|_error| "the identifier is no hex number".to_owned())?;
        let id = if self.is_extended {
            CanId::extended(number).ok_or("a 29-bit identifier is at most 1FFFFFFF")?
        } else {
            let id = u16::try_from(number).ok().and_then(CanId::standard);
            id.ok_or("an 11-bit identifier is at most 7FF")?
        };
        sw_can::data_frame(id, &bytes(&self.data)?).map_err(|fault| fault.to_string())
    }
}

/// The bytes `text` writes in hex.
fn bytes(text: &str) -> Result<Vec<u8>, String> {
    if text.len() > DATA_TEXT_MAX {
        return Err("a frame has at most 64 bytes".to_owned());
    }
    let digits: Option<Vec<u8>> = text
        .chars()
        .filter(|each| !each.is_whitespace())
        .map(|each| each.to_digit(16).and_then(|digit| u8::try_from(digit).ok()))
        .collect();
    let digits = digits.ok_or("the data is no hex")?;
    let (pairs, rest) = digits.as_chunks::<2>();
    if rest.is_empty() {
        Ok(pairs.iter().map(|[high, low]| high << 4 | low).collect())
    } else {
        Err("the data has half a byte".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str, is_extended: bool, data: &str) -> Result<FrameOwned, String> {
        Draft { id: id.to_owned(), is_extended, data: data.to_owned() }.frame()
    }

    #[test]
    fn a_draft_is_a_frame_or_says_what_is_wrong() {
        let frame = draft("0x7ff", false, "01 a0FF").expect("a frame");
        assert_eq!(
            (frame.id.raw(), frame.id.is_extended(), frame.data.as_slice()),
            (0x7FF, false, &[1, 0xA0, 0xFF][..])
        );
        assert!(draft("18FF01FE", true, "").expect("a frame").id.is_extended());
        for (id, is_extended, data) in [
            ("800", false, ""),
            ("20000000", true, ""),
            ("x", false, ""),
            ("1", false, "0"),
            ("1", false, "zz"),
        ] {
            assert!(draft(id, is_extended, data).is_err(), "{id} {data}");
        }
        assert!(draft("1", false, &"00".repeat(9)).is_err(), "no frame has nine bytes");
    }
}

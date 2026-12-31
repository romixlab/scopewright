//! The frame in the send bar, as the person types it.

use sw_api::sw_session_api::{CAN_EVERY_MAX, CAN_EVERY_MIN};
use sw_can::bench::SavedFrame;
use sw_can::id_text;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Millis;

/// Longest text of the data looked at: 64 bytes with a space after each.
const DATA_TEXT_MAX: usize = 256;

/// The time between two sends that the bar begins with, in milliseconds.
const EVERY: &str = "100";

/// The texts of the send bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Draft {
    /// The identifier in hex.
    pub(crate) id: String,
    /// Whether it is a 29-bit one.
    pub(crate) is_extended: bool,
    /// The data in hex, with spaces or without.
    pub(crate) data: String,
    /// The time between two sends, in milliseconds.
    pub(crate) every: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: String::new(),
            is_extended: false,
            data: String::new(),
            every: EVERY.to_owned(),
        }
    }
}

impl Draft {
    /// The texts that `saved` gives; without a time of its own it takes the usual one.
    pub(crate) fn of(saved: &SavedFrame) -> Self {
        Self {
            id: saved.digits().to_owned(),
            is_extended: saved.is_extended(),
            data: saved.data.clone(),
            every: saved.every.map_or_else(|| EVERY.to_owned(), |every| every.get().to_string()),
        }
    }

    /// The frame to save, without a name; the time goes with it where it is one.
    ///
    /// # Errors
    ///
    /// What is wrong with the texts, for the person.
    pub(crate) fn saved(&self) -> Result<SavedFrame, String> {
        let frame = self.frame()?;
        Ok(SavedFrame {
            name: String::new(),
            id: id_text(frame.id),
            data: hex(&frame.data),
            every: self.every().ok(),
        })
    }

    /// The time between two sends.
    ///
    /// # Errors
    ///
    /// What is wrong with it, for the person.
    pub(crate) fn every(&self) -> Result<Millis<u32>, String> {
        let every = self.every.trim().parse::<u32>().ok().map(Millis::new);
        every.filter(|every| (CAN_EVERY_MIN..=CAN_EVERY_MAX).contains(every)).ok_or_else(|| {
            let (min, max) = (CAN_EVERY_MIN.get(), CAN_EVERY_MAX.get());
            format!("the time between two sends is a whole number of milliseconds from {min} to {max}")
        })
    }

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

/// `frame` in a line: its identifier, its data and what sets it apart from a classic frame.
pub(crate) fn frame_text(frame: &FrameOwned) -> String {
    let form = match frame.kind {
        FrameKind::Fd { .. } => "CAN FD",
        FrameKind::Remote { .. } => "remote",
        FrameKind::Data | FrameKind::DataLongDlc { .. } => "",
    };
    let parts = [id_text(frame.id), hex(&frame.data), form.to_owned()];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("  ")
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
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
        Draft {
            id: id.to_owned(),
            is_extended,
            data: data.to_owned(),
            ..Draft::default()
        }
        .frame()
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

    #[test]
    fn a_saved_frame_is_the_same_draft_again() {
        let draft = Draft {
            id: "18ff01fe".to_owned(),
            is_extended: true,
            data: "01a0".to_owned(),
            every: "250".to_owned(),
        };
        let saved = draft.saved().expect("a frame");
        assert_eq!(
            (saved.id.as_str(), saved.data.as_str(), saved.every),
            ("0x18FF01FE", "01 A0", Some(Millis::new(250)))
        );
        assert_eq!(Draft::of(&saved).frame(), draft.frame());
        assert_eq!(Draft::of(&saved).every, "250");
        let short = Draft { id: "1".to_owned(), is_extended: true, ..Draft::default() };
        assert!(Draft::of(&short.saved().expect("a frame")).is_extended, "29 bits stay, however small the number");
    }

    #[test]
    fn a_time_out_of_its_limits_is_none() {
        let every = |text: &str| Draft { every: text.to_owned(), ..Draft::default() }.every();
        assert_eq!(every(" 100 "), Ok(Millis::new(100)));
        for wrong in ["", "0", "1.5", "-1", "3600001"] {
            assert!(every(wrong).is_err(), "{wrong}");
        }
    }
}

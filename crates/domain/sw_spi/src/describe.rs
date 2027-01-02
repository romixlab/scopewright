//! An SPI frame as a person and an agent read it (AI-20): the bytes out and in, in hex, and how many. Which chip was
//! selected the item does not say: that is its track's.

use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_spi::SpiFrameOwned;

/// The fields, and what each means.
const MEANINGS: [(&str, &str); 4] = [
    ("out", "The bytes the controller sent, in hex."),
    ("in", "The bytes the chip sent, in hex."),
    ("length", "How many bytes the frame holds each way."),
    ("truncated", "Whether the frame was longer than the device holds, its rest cut."),
];

/// The crate that defines a frame.
pub const FRAME_CRATE: &str = "ww_spi";
/// A frame's type in [FRAME_CRATE].
pub const FRAME_PATH: &str = "SpiFrame";

/// Class of a frame held whole.
const FRAME_WHOLE: u8 = 0;
/// Class of a frame whose end the device cut.
const FRAME_CUT: u8 = 1;

/// The bytes of a long frame a card shows from its start.
const SHOWN_FIRST: usize = 6;
/// The bytes of a long frame a card shows from its end.
const SHOWN_LAST: usize = 2;

/// The fields of a frame.
const FIELDS: &[FieldDef] = &[
    FieldDef::bytes("out"),
    FieldDef::bytes("in"),
    FieldDef::integer("length", "B"),
    FieldDef::flag("truncated"),
];

/// Tells an [SpiFrameOwned] in shrink_wrap bytes, as a monitor's track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameDescriber;

impl Describe for FrameDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: FRAME_CRATE, path: FRAME_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn shortened(&self, payload: &[u8]) -> Vec<String> {
        let Ok(frame) = SpiFrameOwned::from_ww_bytes_owned(payload) else {
            return Vec::new();
        };
        let (out, back): (&[u8], &[u8]) = (&frame.mosi, &frame.miso);
        crate::cut::shortened(&[("out", hex(out)), ("in", hex(back))])
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "SPI frames",
            hover: "Each frame seen on the bus, from chip select asserted to released, with its bytes out and in.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let frame = SpiFrameOwned::from_ww_bytes_owned(payload).ok()?;
        let sides: [(&'static str, &[u8]); 2] = [("out", &frame.mosi), ("in", &frame.miso)];
        // a side the device does not watch is empty
        let held: Vec<_> = sides.into_iter().filter(|(_, bytes)| !bytes.is_empty()).collect();
        let line: Vec<String> = held.iter().map(|(name, bytes)| format!("{name} {}", spaced(bytes))).collect();
        let line = if line.is_empty() { "no bytes".to_owned() } else { line.join(", ") };
        let length = frame.mosi.len().max(frame.miso.len());
        let class = if frame.truncated { FRAME_CUT } else { FRAME_WHOLE };
        let told = Description::new(line, format!("{length} B"), class);
        let mut told = told.titled("SPI frame".to_owned()).like("frame".to_owned());
        for (name, bytes) in held {
            told.row(name, shortened(bytes)).main();
            told.text(name, spaced(bytes));
        }
        if frame.truncated {
            told.row("cut", "longer than the device holds".to_owned()).mark().main();
        }
        if let Ok(value) = i64::try_from(length) {
            told.measured("length", FieldValue::Integer { value, unit: "B".into() }, Decimals::Places(0)).key();
        }
        told.field("truncated", FieldValue::Flag(frame.truncated));
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        sw_describe::meaning(&MEANINGS, name)
    }
}

/// `bytes` in hex, a space between two: `9F 00`.
fn spaced(bytes: &[u8]) -> String {
    hex(bytes).join(" ")
}

/// Each of `bytes` in hex.
fn hex(bytes: &[u8]) -> Vec<String> {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// `bytes` in hex, the middle of a long run left out: `01 02 03 04 05 06 … 0F 10`.
fn shortened(bytes: &[u8]) -> String {
    let last = bytes.len().saturating_sub(SHOWN_LAST);
    match (bytes.get(..SHOWN_FIRST), bytes.get(last..)) {
        // one byte left out would take the room of the mark that says so
        (Some(first), Some(end)) if last > SHOWN_FIRST + 1 => format!("{} … {}", spaced(first), spaced(end)),
        _ => spaced(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::{Place, Tone};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_spi::Second;

    fn told(mosi: &[u8], miso: &[u8], truncated: bool) -> Description {
        let bytes = |side: &[u8]| MaxLen::new(side.to_vec()).expect("at most 512 bytes");
        let frame = SpiFrameOwned {
            end: Second::micro(5_u32),
            truncated,
            mosi: bytes(mosi),
            miso: bytes(miso),
        };
        let payload = frame.to_ww_bytes_owned().expect("the frame encodes");
        FrameDescriber.describe(&payload, 0, 3).expect("a frame")
    }

    #[test]
    fn a_frame_is_told_by_its_bytes_out_and_in() {
        let told = told(&[0x9F, 0], &[0xFF, 0xEF], false);
        assert_eq!((told.line.as_str(), told.short.as_str(), told.class), ("out 9F 00, in FF EF", "2 B", FRAME_WHOLE));
        assert_eq!(told.title.as_deref(), Some("SPI frame"));
        let rows: Vec<_> = told.rows().iter().map(|row| (&*row.name, row.text.as_str(), row.place)).collect();
        let expected = [
            ("out", "9F 00", Place::Main),
            ("in", "FF EF", Place::Main),
            ("length", "2", Place::Key(Tone::Plain)),
        ];
        assert_eq!(rows, expected);
        assert!(FrameDescriber.describe(&[], 0, 3).is_none(), "no bytes are no frame");
    }

    #[test]
    fn a_frame_keeps_as_many_bytes_as_fit() {
        let bytes = |side: &[u8]| MaxLen::new(side.to_vec()).expect("at most 512 bytes");
        let frame = SpiFrameOwned {
            end: Second::micro(5_u32),
            truncated: false,
            mosi: bytes(&[0x9F, 0, 0]),
            miso: bytes(&[0xFF, 0xEF, 0x40]),
        };
        let cut = FrameDescriber.shortened(&frame.to_ww_bytes_owned().expect("the frame encodes"));
        assert_eq!(cut[..2], ["out 9F 00…, in FF EF…", "out 9F…, in FF…"]);
        assert!(FrameDescriber.shortened(&[]).is_empty(), "no bytes are no frame");
    }

    #[test]
    fn a_card_leaves_out_the_middle_of_a_long_frame_and_the_field_holds_it_all() {
        let bytes: Vec<u8> = (1..=16).collect();
        let long = told(&bytes, &[], false);
        assert_eq!(long.rows()[0].text, "01 02 03 04 05 06 … 0F 10");
        assert_eq!(long.fields()[0].value, FieldValue::Text(spaced(&bytes)));
        assert!(long.rows().iter().all(|row| row.name != "in"), "a side nobody watched has no row");
        assert_eq!(told(&bytes[..9], &[], false).rows()[0].text, "01 02 03 04 05 06 07 08 09");
    }

    #[test]
    fn a_frame_the_device_cut_says_so() {
        let cut = told(&[1], &[2], true);
        assert_eq!(cut.class, FRAME_CUT);
        assert!(cut.rows().iter().any(|row| row.name == "cut" && row.marked), "{cut:?}");
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = told(&[0x9F, 0], &[0xFF, 0xEF], true);
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}

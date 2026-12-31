//! How a camera's packet is told as text: what it is and how large, never its bytes, which are the picture.

use crate::frames::bytes_of;
use crate::track::PACKET_CRATE;
use eventfull_core::{FrameType, PACKET_PATH, Packet};
use std::sync::Arc;
use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind, Linked, meaning};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// Class of a frame predicted from others.
const PREDICTED: u8 = 0;
/// Class of a frame that is decoded without any other.
const KEY: u8 = 1;

/// The fields of a packet, each with what it is.
const ABOUT: [(&str, &str); 3] = [
    ("type", "How it is compressed: IDR and I alone, P from earlier frames, B from later ones too."),
    ("key frame", "Whether a decoder can begin at it."),
    ("size", "How large it is as compressed."),
];

/// The same as their definitions, in the order told.
const FIELDS: [FieldDef; 3] = [FieldDef::text("type"), FieldDef::flag("key frame"), FieldDef::integer("size", "B")];

inventory::submit!(Linked { make: || Arc::new(PacketDescriber) });

/// Tells a packet.
struct PacketDescriber;

impl Describe for PacketDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: PACKET_CRATE, path: PACKET_PATH }
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let Ok(packet) = Packet::from_ww_bytes(payload) else {
            // told as nothing, its bytes would show as they are
            return Some(damaged(payload.len()));
        };
        let (name, size) = (name_of(packet.frame_type), bytes_of(&packet));
        let class = if packet.keyframe { KEY } else { PREDICTED };
        let mut told = Description::new(format!("{name} {size} B"), name.to_owned(), class).titled(format!("{name} frame"));
        told.row("type", name.to_owned());
        told.text("type", name.to_owned());
        told.row("key frame", if packet.keyframe { "yes" } else { "no" }.to_owned());
        told.field("key frame", FieldValue::Flag(packet.keyframe));
        let size = FieldValue::Integer { value: i64::try_from(size).unwrap_or(i64::MAX), unit: "B".into() };
        told.measured("size", size, Decimals::Places(0));
        Some(told)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "camera frames",
            hover: "Each frame of a camera, from when it came to the next one.",
        })
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(&FIELDS)
    }

    fn about(&self, name: &str) -> Option<&str> {
        meaning(&ABOUT, name)
    }
}

/// What is told of `size` bytes that are no whole packet.
fn damaged(size: usize) -> Description {
    let mut told = Description::new(format!("damaged frame {size} B"), "damaged".to_owned(), PREDICTED).titled("Damaged frame".to_owned());
    told.row("type", "damaged".to_owned());
    told.text("type", "damaged".to_owned());
    told
}

/// The short name of a type of frame.
fn name_of(frame_type: FrameType) -> &'static str {
    match frame_type {
        FrameType::Idr => "IDR",
        FrameType::I => "I",
        FrameType::P => "P",
        FrameType::B => "B",
        FrameType::Sound => "sound",
        FrameType::Picture | FrameType::Other | FrameType::Unknown(_) => "frame",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{Camera, reading};
    use sw_describe::Describers;

    #[test]
    fn a_packet_is_told_without_its_bytes() {
        let mut all = Describers::default();
        all.register_linked();
        let describer = all.of(PACKET_CRATE, PACKET_PATH).expect("it registers itself");
        reading(&Camera::of_frames(2), |frames| {
            let told: Vec<_> = frames.payloads().iter().filter_map(|bytes| describer.describe(bytes, 0, 5)).collect();
            assert_eq!(told.iter().map(|told| told.line.as_str()).collect::<Vec<_>>(), ["IDR 2400 B", "P 600 B"]);
            for told in told {
                let fields = describer.fields().expect("known before an item is read");
                assert!(told.fields().iter().all(|field| fields.iter().any(|def| def.takes(field))), "{told:?}");
                assert_eq!(told.rows().len(), fields.len(), "a row for each field and no other, such as its bytes");
            }
        });
    }

    #[test]
    fn a_damaged_packet_is_told_without_its_bytes_too() {
        let told = PacketDescriber.describe(&[0xff, 0xee], 0, 5).expect("else its bytes would show");
        assert_eq!(told.line, "damaged frame 2 B");
    }
}

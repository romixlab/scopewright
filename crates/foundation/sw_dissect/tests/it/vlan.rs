//! A VLAN tag, told as text.

use crate::told::{bytes, told};
use sw_dissect::{Input, Sink, dissect};
use sw_items::net::{FrameNumber, LinkType, Vlan};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::Bytes;

/// The items of one track.
struct Items {
    track: &'static str,
    items: Vec<Vec<u8>>,
}

impl Sink for Items {
    fn takes_items(&self) -> bool {
        true
    }

    fn item(&mut self, track: &'static str, item: &[u8]) {
        if track == self.track {
            self.items.push(item.to_vec());
        }
    }
}

/// The items the Ethernet frame `data`, captured whole as frame 1, puts on `track`.
pub fn items_on(track: &'static str, data: &[u8]) -> Vec<Vec<u8>> {
    let mut sink = Items { track, items: Vec::new() };
    let number = FrameNumber::try_new(1).expect("from 1");
    let length = Bytes::new(data.len() as u32);
    dissect(Input { number, link: LinkType::ETHERNET, length, data }, &mut sink);
    sink.items
}

/// VLAN 5 of priority 3, drop eligible, around VLAN 100 of priority 0, around 4 bytes of an EtherType for experiments.
fn tagged_twice() -> Vec<u8> {
    bytes(
        "02 00 00 00 00 02  02 00 00 00 00 01  88 a8
         70 05 81 00
         00 64 88 b5  70 69 6e 67",
    )
}

/// A frame of VLAN 5 that has `number` in the place of the EtherType, padded to 60 bytes.
fn with_number(number: [u8; 2]) -> Vec<u8> {
    let mut frame = bytes("02 00 00 00 00 02  02 00 00 00 00 01  81 00  00 05");
    frame.extend(number);
    frame.extend([0x42, 0x42, 0x03]);
    frame.resize(60, 0);
    frame
}

#[test]
fn a_tag_in_a_tag_is_two_layers_and_two_items() {
    let frame = tagged_twice();
    let told = told((LinkType::ETHERNET, &frame, frame.len()));
    let expected = "Ethernet @0
  eth.dst 02:00:00:00:00:02 @0+6
  eth.src 02:00:00:00:00:01 @6+6
  eth.type 0x88a8 @12+2
VLAN tag @14
  vlan.priority 3 @14+2
  vlan.dei yes @14+2
  vlan.id 5 @14+2
  vlan.etype 0x8100 @16+2
VLAN tag @18
  vlan.priority 0 @18+2
  vlan.dei no @18+2
  vlan.id 100 @18+2
  vlan.etype 0x88b5 @20+2
data @22+4";
    assert_eq!(told.lines.join("\n"), expected);
    assert_eq!(told.tracks, ["ethernet", "vlan", "vlan"]);

    let items = items_on("vlan", &frame);
    let tags: Vec<Vlan> = items.iter().map(|item| Vlan::from_ww_bytes(item).expect("a tag")).collect();
    let number = FrameNumber::try_new(1).expect("from 1");
    let outer = Vlan {
        frame: number,
        id: 5,
        priority: 3,
        drop_eligible: true,
        ether_type: 0x8100,
    };
    let inner = Vlan {
        frame: number,
        id: 100,
        priority: 0,
        drop_eligible: false,
        ether_type: 0x88b5,
    };
    assert_eq!(tags, [outer, inner]);
}

#[test]
fn every_bit_of_the_highest_priority_and_vlan_is_read() {
    let mut frame = tagged_twice();
    frame.splice(14..16, [0xef, 0xff]);
    let told = told((LinkType::ETHERNET, &frame, frame.len()));
    for line in ["  vlan.priority 7 @14+2", "  vlan.dei no @14+2", "  vlan.id 4095 @14+2"] {
        assert!(told.lines.iter().any(|told| told == line), "{line} in {:?}", told.lines);
    }
}

#[test]
fn a_number_below_1536_is_the_length_of_the_data() {
    let told_of = told((LinkType::ETHERNET, &with_number([0x00, 0x03]), 60));
    let text = told_of.lines.join("\n");
    assert!(text.ends_with("  vlan.id 5 @14+2\n  vlan.len 3 @16+2\ndata @18+3"), "{text}");
    assert_eq!(told_of.tracks, ["ethernet", "vlan"]);

    let too_long = told((LinkType::ETHERNET, &with_number([0x05, 0xff]), 60));
    assert!(too_long.lines.contains(&"  vlan.len 1535 @16+2".to_owned()), "{:?}", too_long.lines);
    assert!(too_long.lines.contains(&"! vlan @18: a length that cannot be".to_owned()), "{:?}", too_long.lines);

    let text = told((LinkType::ETHERNET, &with_number([0x06, 0x00]), 60)).lines.join("\n");
    assert!(text.ends_with("  vlan.etype 0x0600 @16+2\ndata @18+42"), "{text}");
}

#[test]
fn a_tag_cut_in_the_middle_tells_what_was_kept() {
    let frame = tagged_twice();
    let cut = told((LinkType::ETHERNET, frame.get(..16).expect("bytes"), frame.len()));
    assert_eq!(
        cut.lines.last().map(String::as_str),
        Some("! vlan @16: the capture kept too few bytes of the frame")
    );
    assert!(cut.lines.contains(&"  vlan.id 5 @14+2".to_owned()), "{:?}", cut.lines);
    assert_eq!(cut.tracks, ["ethernet"], "no item of a tag that is not whole");
}

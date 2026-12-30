//! An ARP packet, told as text.

use crate::told::{bytes, told};
use crate::vlan::items_on;
use sw_items::net::{Arp, FrameNumber, Ipv4Address, LinkType, MacAddress};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// 192.0.2.1 asks everybody for the MAC address of 192.0.2.2, padded to the 60 bytes of the shortest Ethernet frame.
fn question() -> Vec<u8> {
    let mut frame = bytes(
        "ff ff ff ff ff ff  02 00 00 00 00 01  08 06
         00 01 08 00 06 04 00 01
         02 00 00 00 00 01 c0 00 02 01
         00 00 00 00 00 00 c0 00 02 02",
    );
    frame.resize(60, 0);
    frame
}

/// An ARP packet that begins with the 8 bytes `header`, in a frame of `length` bytes that are otherwise 0.
fn of_header(header: &str, length: usize) -> Vec<u8> {
    let mut frame = bytes("ff ff ff ff ff ff  02 00 00 00 00 01  08 06");
    frame.extend(bytes(header));
    frame.resize(length, 0);
    frame
}

#[test]
fn a_question_is_told_without_the_padding() {
    let told = told((LinkType::ETHERNET, &question(), 60));
    let expected = "Ethernet @0
  eth.dst ff:ff:ff:ff:ff:ff @0+6
  eth.src 02:00:00:00:00:01 @6+6
  eth.type 0x0806 @12+2
ARP @14
  arp.hw.type 1 @14+2
  arp.proto.type 0x0800 @16+2
  arp.hw.size 6 @18+1
  arp.proto.size 4 @19+1
  arp.opcode 1 @20+2
  arp.src.hw_mac 02:00:00:00:00:01 @22+6
  arp.src.proto_ipv4 192.0.2.1 @28+4
  arp.dst.hw_mac 00:00:00:00:00:00 @32+6
  arp.dst.proto_ipv4 192.0.2.2 @38+4";
    assert_eq!(told.lines.join("\n"), expected);
    assert_eq!(told.tracks, ["ethernet", "arp"]);
}

#[test]
fn the_item_holds_who_asks_and_who_is_asked_for() {
    let mut frame = question();
    let mut expected = Arp {
        frame: FrameNumber::try_new(1).expect("from 1"),
        operation: 1,
        sender_mac: MacAddress([2, 0, 0, 0, 0, 1]),
        sender_ip: Ipv4Address([192, 0, 2, 1]),
        target_mac: MacAddress([0; 6]),
        target_ip: Ipv4Address([192, 0, 2, 2]),
    };
    // 8 asks for the address of a device (RFC 2390), which has the same fields
    for operation in [1, 8] {
        *frame.get_mut(21).expect("the operation") = operation;
        expected.operation = operation.into();
        let items = items_on("arp", &frame);
        let packets: Vec<Arp> = items.iter().map(|item| Arp::from_ww_bytes(item).expect("a packet")).collect();
        assert_eq!(packets, [expected]);
    }
}

#[test]
fn a_question_in_a_vlan_is_read() {
    let mut frame = question();
    frame.splice(12..12, [0x81, 0x00, 0x00, 0x05]);
    let told = told((LinkType::ETHERNET, &frame, frame.len()));
    assert_eq!(told.tracks, ["ethernet", "vlan", "arp"]);
    assert_eq!(told.lines.last().map(String::as_str), Some("  arp.dst.proto_ipv4 192.0.2.2 @42+4"));
}

#[test]
fn addresses_of_another_kind_are_skipped_by_their_sizes() {
    // InfiniBand with its 20 bytes: 8 + 2 * (20 + 4) = 56 bytes from byte 14 on, then 5 of padding
    let told_of = told((LinkType::ETHERNET, &of_header("00 20 08 00 14 04 00 01", 75), 75));
    let expected = "ARP @14
  arp.hw.type 32 @14+2
  arp.proto.type 0x0800 @16+2
  arp.hw.size 20 @18+1
  arp.proto.size 4 @19+1
  arp.opcode 1 @20+2";
    let text = told_of.lines.join("\n");
    assert!(text.ends_with(expected), "{text}");
    assert_eq!(told_of.tracks, ["ethernet"], "no item with made-up addresses");

    // Ethernet and IPv4, but MAC addresses of 8 bytes
    let odd = told((LinkType::ETHERNET, &of_header("00 01 08 00 08 04 00 01", 60), 60));
    assert_eq!(odd.lines.last().map(String::as_str), Some("  arp.opcode 1 @20+2"));
    assert_eq!(odd.tracks, ["ethernet"]);
}

#[test]
fn addresses_that_do_not_fit_are_told() {
    let long = told((LinkType::ETHERNET, &of_header("00 01 08 00 ff ff 00 01", 60), 60));
    assert!(long.lines.contains(&"! arp @60: the frame ends too early".to_owned()), "{:?}", long.lines);
    let cut = told((LinkType::ETHERNET, question().get(..32).expect("bytes"), 60));
    assert_eq!(cut.lines.last().map(String::as_str), Some("! arp @32: the capture kept too few bytes of the frame"));
    assert!(cut.lines.contains(&"  arp.src.proto_ipv4 192.0.2.1 @28+4".to_owned()), "{:?}", cut.lines);
    assert_eq!(cut.tracks, ["ethernet"], "no item of a packet that is not whole");
}

#[test]
fn a_capture_that_cut_only_the_padding_cut_nothing() {
    let cut = told((LinkType::ETHERNET, question().get(..42).expect("bytes"), 60));
    assert_eq!(cut.lines.last().map(String::as_str), Some("  arp.dst.proto_ipv4 192.0.2.2 @38+4"));
    assert_eq!(cut.tracks, ["ethernet", "arp"]);
}

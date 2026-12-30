//! UDP over IPv4 over Ethernet.

use crate::told::{bytes, told};
use sw_items::net::LinkType;

/// A datagram of 4 bytes from 192.0.2.1:12345 to 192.0.2.2:53000, padded to the 60 bytes of the shortest Ethernet frame.
fn frame() -> Vec<u8> {
    let mut frame = bytes(
        "02 00 00 00 00 02  02 00 00 00 00 01  08 00
         45 00 00 20 00 01 40 00 40 11 b6 c8 c0 00 02 01 c0 00 02 02
         30 39 cf 08 00 0c 00 00  70 69 6e 67",
    );
    frame.resize(60, 0);
    frame
}

#[test]
fn a_datagram_is_told_layer_by_layer_without_the_padding() {
    let told = told((LinkType::ETHERNET, &frame(), 60));
    let expected = "Ethernet @0
  eth.dst 02:00:00:00:00:02 @0+6
  eth.src 02:00:00:00:00:01 @6+6
  eth.type 0x0800 @12+2
IPv4 @14
  ip.version 4 @14+1
  ip.hdr_len 20 @14+1
  ip.dsfield 0x0000 @15+1
  ip.len 32 @16+2
  ip.id 0x0001 @18+2
  ip.flags @20+2
    ip.flags.df yes @20+2
    ip.flags.mf no @20+2
  ip.frag_offset 0 @20+2
  ip.ttl 64 @22+1
  ip.proto 17 @23+1
  ip.checksum 0xb6c8 @24+2
  ip.src 192.0.2.1 @26+4
  ip.dst 192.0.2.2 @30+4
UDP @34
  udp.srcport 12345 @34+2
  udp.dstport 53000 @36+2
  udp.length 12 @38+2
  udp.checksum 0x0000 @40+2
  UDP 192.0.2.1:12345 > 192.0.2.2:53000: 4 bytes
data @42+4";
    assert_eq!(told.lines.join("\n"), expected);
    assert_eq!(told.tracks, ["ethernet", "ipv4", "udp"]);
}

#[test]
fn a_cut_frame_tells_what_was_kept_and_that_the_capture_cut_it() {
    let frame = frame();
    let cut = told((LinkType::ETHERNET, frame.get(..36).expect("bytes"), 60));
    assert_eq!(cut.lines.last().map(String::as_str), Some("! udp @36: the capture kept too few bytes of the frame"));
    assert!(cut.lines.iter().any(|line| line.starts_with("  udp.srcport 12345")), "{:?}", cut.lines);
    assert_eq!(cut.tracks, ["ethernet", "ipv4"], "no item of a header that is not whole");
    let short = told((LinkType::ETHERNET, frame.get(..20).expect("bytes"), 20));
    assert_eq!(short.lines.last().map(String::as_str), Some("! ip @20: the frame ends too early"));
}

#[test]
fn damage_is_told_where_it_is() {
    let mut frame = frame();
    *frame.get_mut(22).expect("the time to live") = 63;
    let told_of = told((LinkType::ETHERNET, &frame, 60));
    assert!(told_of.lines.contains(&"! ip @24: the checksum does not match".to_owned()), "{:?}", told_of.lines);
    assert_eq!(told_of.tracks, ["ethernet", "ipv4", "udp"], "it is read all the same");
    *frame.get_mut(39).expect("the length") = 3;
    let told_of = told((LinkType::ETHERNET, &frame, 60));
    assert!(told_of.lines.contains(&"! udp @38: a length that cannot be".to_owned()), "{:?}", told_of.lines);
}

#[test]
fn bytes_of_no_known_link_are_data() {
    assert_eq!(told((LinkType::CAN_SOCKETCAN, &[1, 2], 2)).lines, ["data @0+2"]);
}

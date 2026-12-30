//! An ICMP message of either version of IP, told as text.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::ipv6::{frame as of_ipv6, item, whole};
use crate::told::{Told, bytes, told};
use sw_items::net::{Icmp, IcmpEcho, IpVersion, LinkType};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// A packet of IPv4 with a UDP datagram of 4 bytes, as an error quotes it.
const QUOTED: &str = "45 00 00 20 00 01 40 00 40 11 b6 c8 c0 00 02 01 c0 00 02 02  30 39 cf 08 00 0c 00 00 70 69 6e 67";

/// The Ethernet frame of an IPv4 packet that carries `message`, which begins at byte 34.
fn of_ipv4(message: &[u8]) -> Vec<u8> {
    let mut frame = bytes("02 00 00 00 00 02  02 00 00 00 00 01  08 00  45 00");
    frame.extend((20 + message.len() as u16).to_be_bytes());
    // no checksum, as a network card is given it
    frame.extend(bytes("00 01 40 00 40 01 00 00 c0 00 02 01 c0 00 02 02"));
    frame.extend(message);
    frame
}

/// The lines from the layer `title` on.
fn from_layer<'t>(told: &'t Told, title: &str) -> Vec<&'t str> {
    told.lines.iter().map(String::as_str).skip_while(|line| !line.starts_with(title)).collect()
}

/// The version, type, code and echo in the item of `frame`.
fn message(frame: &[u8]) -> (IpVersion, u8, u8, Option<IcmpEcho>) {
    let item = item("icmp", frame);
    let message = Icmp::from_ww_bytes(&item).expect("a message");
    (message.version, message.message_type, message.code, message.echo)
}

#[test]
fn an_echo_and_its_reply_have_an_identifier_and_a_sequence_number() {
    let echo = of_ipv4(&bytes("08 00 12 34 01 02 00 05 70 69 6e 67"));
    let told = whole(&echo);
    let expected = [
        "ICMP @34",
        "  icmp.type 8 @34+1",
        "  icmp.code 0 @35+1",
        "  icmp.checksum 0x1234 @36+2",
        "  icmp.ident 258 @38+2",
        "  icmp.seq 5 @40+2",
        "data @42+4",
    ];
    assert_eq!(from_layer(&told, "ICMP"), expected);
    assert_eq!(told.tracks, ["ethernet", "ipv4", "icmp"]);
    let numbers = Some(IcmpEcho { id: 258, sequence: 5 });
    assert_eq!(message(&echo), (IpVersion::V4, 8, 0, numbers));
    assert_eq!(message(&of_ipv4(&bytes("00 00 12 34 01 02 00 05"))), (IpVersion::V4, 0, 0, numbers));
    for message_type in [128, 129] {
        let frame = of_ipv6(58, &[&[message_type, 0, 0x12, 0x34, 1, 2, 0, 5]]);
        assert_eq!(message(&frame), (IpVersion::V6, message_type, 0, numbers));
    }
}

#[test]
fn the_packet_an_error_quotes_is_data_and_no_traffic() {
    let mut unreachable = bytes("03 03 12 34 00 00 00 00");
    unreachable.extend(bytes(QUOTED));
    let frame = of_ipv4(&unreachable);
    let told = whole(&frame);
    let expected = [
        "ICMP @34",
        "  icmp.type 3 @34+1",
        "  icmp.code 3 @35+1",
        "  icmp.checksum 0x1234 @36+2",
        "data @38+36",
    ];
    assert_eq!(from_layer(&told, "ICMP"), expected, "no layer and no segment after it");
    assert_eq!(told.tracks, ["ethernet", "ipv4", "icmp"]);
    assert_eq!(message(&frame), (IpVersion::V4, 3, 3, None));

    // packet too big, which holds the size that would pass
    let mut too_big = bytes("02 00 12 34 00 00 05 00");
    too_big.extend(bytes(QUOTED));
    let frame = of_ipv6(58, &[&too_big]);
    let told = whole(&frame);
    assert_eq!(told.lines.last().map(String::as_str), Some("data @58+36"));
    assert_eq!(told.tracks, ["ethernet", "ipv6", "icmp"]);
    assert_eq!(message(&frame), (IpVersion::V6, 2, 0, None));
}

#[test]
fn the_types_of_one_version_are_not_those_of_the_other() {
    // 8 is an echo of IPv4 alone, 128 one of IPv6 alone
    assert_eq!(message(&of_ipv6(58, &[&[8, 0, 0, 0, 1, 2, 0, 5]])).3, None);
    assert_eq!(message(&of_ipv4(&[128, 0, 0, 0, 1, 2, 0, 5])).3, None);
}

#[test]
fn a_cut_echo_tells_what_was_kept() {
    let echo = of_ipv4(&bytes("08 00 12 34 01 02 00 05"));
    let cut = told((LinkType::ETHERNET, &echo[..40], echo.len()));
    let expected = [
        "ICMP @34",
        "  icmp.type 8 @34+1",
        "  icmp.code 0 @35+1",
        "  icmp.checksum 0x1234 @36+2",
        "  icmp.ident 258 @38+2",
        "! icmp @40: the capture kept too few bytes of the frame",
    ];
    assert_eq!(from_layer(&cut, "ICMP"), expected);
    assert_eq!(cut.tracks, ["ethernet", "ipv4"]);
    let short = whole(&of_ipv4(&[8, 0, 0x12]));
    assert_eq!(short.lines.last().map(String::as_str), Some("data @36+1"));
    assert!(short.lines.contains(&"! icmp @37: the frame ends too early".to_owned()), "{:?}", short.lines);
}

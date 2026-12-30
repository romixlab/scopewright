//! The header of a TCP segment, told as text.

use crate::told::{Told, bytes, told};
use sw_items::net::LinkType;

/// Where the segment begins: after Ethernet and an IPv4 header without options.
const SEGMENT: usize = 34;

/// The frame of the TCP `segment`, in hex, from 192.0.2.1 to 192.0.2.2 in an IPv4 packet of `length` bytes.
fn frame(length: u16, segment: &str) -> Vec<u8> {
    let mut frame = bytes("02 00 00 00 00 02  02 00 00 00 00 01  08 00  45 00");
    frame.extend(length.to_be_bytes());
    // a checksum of 0: the network card was to write it
    frame.extend(bytes("00 01 40 00 40 06 00 00 c0 00 02 01 c0 00 02 02"));
    frame.extend(bytes(segment));
    frame
}

/// A SYN from port 50000 to 443 with the option of a segment of at most 1460 bytes, padded to the 60 bytes of the shortest
/// Ethernet frame.
fn request() -> Vec<u8> {
    let mut frame = frame(44, "c3 50 01 bb 00 00 03 e8 00 00 00 00 60 02 fa f0 12 34 00 00 02 04 05 b4");
    frame.resize(60, 0);
    frame
}

/// The lines of the TCP layer and of what follows it.
fn of_tcp(told: &Told) -> Vec<&str> {
    told.lines.iter().map(String::as_str).skip_while(|line| *line != "TCP @34").collect()
}

#[test]
fn a_header_is_told_with_its_flags_and_options_without_the_padding() {
    let told = told((LinkType::ETHERNET, &request(), 60));
    let expected = "TCP @34
  tcp.srcport 50000 @34+2
  tcp.dstport 443 @36+2
  tcp.seq_raw 1000 @38+4
  tcp.ack_raw 0 @42+4
  tcp.hdr_len 24 @46+1
  tcp.flags 0x0002 @47+1
  tcp.flags @47+1
    tcp.flags.cwr no @47+1
    tcp.flags.ece no @47+1
    tcp.flags.urg no @47+1
    tcp.flags.ack no @47+1
    tcp.flags.push no @47+1
    tcp.flags.reset no @47+1
    tcp.flags.syn yes @47+1
    tcp.flags.fin no @47+1
  tcp.window_size_value 64240 @48+2
  tcp.checksum 0x1234 @50+2
  tcp.urgent_pointer 0 @52+2
  tcp.len 0 @54+0
  TCP 192.0.2.1:50000 > 192.0.2.2:443: 0 bytes
  tcp.options 02 04 05 b4 @54+4";
    assert_eq!(of_tcp(&told).join("\n"), expected);
    assert_eq!(told.tracks, ["ethernet", "ipv4", "tcp"]);
}

#[test]
fn each_flag_is_its_bit_of_the_header() {
    // RFC 9293, 3.1: from the highest bit CWR, ECE, URG, ACK, PSH, RST, SYN, FIN
    let names = ["cwr", "ece", "urg", "ack", "push", "reset", "syn", "fin"];
    for (at, name) in names.into_iter().enumerate() {
        let mut frame = request();
        *frame.get_mut(47).expect("the flags") = 0x80 >> at;
        let told = told((LinkType::ETHERNET, &frame, 60));
        let set: Vec<_> = told.lines.iter().filter(|line| line.contains("tcp.flags.") && line.contains(" yes ")).collect();
        assert_eq!(set, [&format!("    tcp.flags.{name} yes @47+1")]);
    }
}

#[test]
fn the_data_is_as_long_as_the_headers_say_when_the_capture_kept_none_of_it() {
    // 20 bytes of IPv4, 20 of TCP and 1000 of data; the capture kept the headers alone
    let frame = frame(1040, "c3 50 01 bb 00 00 03 e8 00 00 00 07 50 18 fa f0 00 00 00 00");
    let told = told((LinkType::ETHERNET, &frame, 1054));
    let lines = of_tcp(&told);
    assert!(lines.contains(&"  tcp.len 1000 @54+0"), "{lines:?}");
    assert_eq!(lines.last(), Some(&"  TCP 192.0.2.1:50000 > 192.0.2.2:443: 1000 bytes"), "nothing is wrong with it");
}

#[test]
fn the_data_follows_the_header() {
    let mut frame = frame(43, "c3 50 01 bb 00 00 03 e8 00 00 00 07 50 18 fa f0 00 00 00 00 61 62 63");
    frame.resize(60, 0);
    let told = told((LinkType::ETHERNET, &frame, 60));
    let lines = of_tcp(&told);
    assert!(lines.contains(&"  tcp.len 3 @54+0"), "{lines:?}");
    assert_eq!(lines.last(), Some(&"data @54+3"));
}

#[test]
fn a_header_length_that_cannot_be_is_told_where_it_is() {
    // 4 words are fewer than a header has, 7 are more than the 24 bytes of the segment
    for (words, header) in [(0x40, 16), (0x70, 28)] {
        let mut frame = request();
        *frame.get_mut(SEGMENT + 12).expect("the header length") = words;
        let told = told((LinkType::ETHERNET, &frame, 60));
        let lines = of_tcp(&told);
        assert!(lines.contains(&"! tcp @46: a length that cannot be"), "{lines:?}");
        assert!(lines.contains(&format!("  tcp.hdr_len {header} @46+1").as_str()), "{lines:?}");
        assert!(
            !lines.iter().any(|line| line.trim_start().starts_with("tcp.len")),
            "its data is not known: {lines:?}"
        );
        assert_eq!(told.tracks, ["ethernet", "ipv4", "tcp"], "what was read stands");
    }
}

#[test]
fn a_cut_header_tells_what_was_kept() {
    let frame = request();
    let in_options = told((LinkType::ETHERNET, frame.get(..56).expect("bytes"), 58));
    let lines = of_tcp(&in_options);
    assert!(lines.contains(&"! tcp @56: the capture kept too few bytes of the frame"), "{lines:?}");
    assert!(lines.contains(&"  tcp.len 0 @54+0"), "{lines:?}");
    assert_eq!(in_options.tracks, ["ethernet", "ipv4", "tcp"], "the fields before the options are whole");
    let in_fields = told((LinkType::ETHERNET, frame.get(..44).expect("bytes"), 58));
    let lines = of_tcp(&in_fields);
    assert!(lines.contains(&"  tcp.seq_raw 1000 @38+4"), "{lines:?}");
    assert!(lines.contains(&"! tcp @44: the capture kept too few bytes of the frame"), "{lines:?}");
    assert_eq!(in_fields.tracks, ["ethernet", "ipv4"], "no item of a header that is not whole");
}

//! The header of an IPv6 packet, told as text.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::told::{Told, bytes, told};
use sw_dissect::{Input, Sink, dissect};
use sw_items::net::{FrameNumber, Ipv6, LinkType};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::Bytes;

/// A UDP datagram of 4 bytes.
const DATAGRAM: [u8; 12] = [0x30, 0x39, 0xcf, 0x08, 0, 12, 0, 0, b'p', b'i', b'n', b'g'];
/// Options of 8 bytes that say nothing, before a UDP datagram.
const PADDING: [u8; 8] = [17, 0, 1, 4, 0, 0, 0, 0];

/// The Ethernet frame of a packet from 2001:db8::1 to 2001:db8::2 that carries `parts`, the first of number `next`. The
/// packet begins at byte 14, what it carries at 54.
pub fn frame(next: u8, parts: &[&[u8]]) -> Vec<u8> {
    let payload = parts.concat();
    let mut frame = bytes("02 00 00 00 00 02  02 00 00 00 00 01  86 dd  60 00 00 00");
    frame.extend((payload.len() as u16).to_be_bytes());
    frame.extend([next, 64]);
    frame.extend(bytes("20 01 0d b8 00 00 00 00 00 00 00 00 00 00 00 01"));
    frame.extend(bytes("20 01 0d b8 00 00 00 00 00 00 00 00 00 00 00 02"));
    frame.extend(payload);
    frame
}

/// What is told of the whole `frame`.
pub fn whole(frame: &[u8]) -> Told {
    told((LinkType::ETHERNET, frame, frame.len()))
}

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

/// The bytes of the only item that `frame` puts on `track`.
pub fn item(track: &'static str, frame: &[u8]) -> Vec<u8> {
    let mut items = Items { track, items: Vec::new() };
    let number = FrameNumber::try_new(7).expect("from 1");
    let length = Bytes::new(frame.len() as u32);
    dissect(Input { number, link: LinkType::ETHERNET, length, data: frame }, &mut items);
    assert_eq!(items.items.len(), 1, "items of {track}");
    items.items.remove(0)
}

/// The protocol and the fragment offset in the item of `frame`.
fn carried(frame: &[u8]) -> (Option<u8>, Option<u16>) {
    let item = item("ipv6", frame);
    let header = Ipv6::from_ww_bytes(&item).expect("a header");
    (header.protocol, header.fragment_offset.map(|offset| offset.get()))
}

#[track_caller]
fn assert_tells(told: &Told, line: &str) {
    assert!(told.lines.iter().any(|told| told == line), "no {line:?} in {:#?}", told.lines);
}

#[track_caller]
fn assert_sound(told: &Told) {
    assert!(!told.lines.iter().any(|line| line.starts_with('!')), "{:#?}", told.lines);
}

#[test]
fn an_echo_request_is_told_layer_by_layer_without_the_padding() {
    let mut frame = frame(58, &[&bytes("80 00 12 34 00 07 00 09 70 69 6e 67")]);
    // traffic class 0xb8, flow label 0x12345
    frame[14..18].copy_from_slice(&bytes("6b 81 23 45"));
    frame.extend([0; 4]);
    let told = whole(&frame);
    let expected = "Ethernet @0
  eth.dst 02:00:00:00:00:02 @0+6
  eth.src 02:00:00:00:00:01 @6+6
  eth.type 0x86dd @12+2
IPv6 @14
  ipv6.version 6 @14+1
  ipv6.tclass 0x00b8 @14+2
  ipv6.flow 0x12345 @15+3
  ipv6.plen 12 @18+2
  ipv6.nxt 58 @20+1
  ipv6.hlim 64 @21+1
  ipv6.src 2001:db8::1 @22+16
  ipv6.dst 2001:db8::2 @38+16
ICMPv6 @54
  icmpv6.type 128 @54+1
  icmpv6.code 0 @55+1
  icmpv6.checksum 0x1234 @56+2
  icmpv6.echo.identifier 7 @58+2
  icmpv6.echo.sequence_number 9 @60+2
data @62+4";
    assert_eq!(told.lines.join("\n"), expected);
    assert_eq!(told.tracks, ["ethernet", "ipv6", "icmp"]);
    let item = item("ipv6", &frame);
    let header = Ipv6::from_ww_bytes(&item).expect("a header");
    assert_eq!(header.frame.get(), 7);
    assert_eq!(
        (header.source.to_string(), header.destination.to_string()),
        ("2001:db8::1".into(), "2001:db8::2".into())
    );
    assert_eq!((header.protocol, header.hop_limit), (Some(58), 64));
    assert_eq!((header.payload_length.get(), header.flow_label, header.fragment_offset), (12, 0x12345, None));
}

#[test]
fn extension_headers_are_walked_to_the_protocol_after_them() {
    let hop_by_hop = [43, 0, 1, 4, 0, 0, 0, 0];
    // 2 units of 8 bytes beyond the first 8
    let mut routing = [0; 24];
    routing[..2].copy_from_slice(&[60, 2]);
    let destination = [51, 0, 1, 4, 0, 0, 0, 0];
    // 6 units of 4 bytes, less 2
    let mut authentication = [0; 24];
    authentication[..2].copy_from_slice(&[17, 4]);
    let frame = frame(0, &[&hop_by_hop, &routing, &destination, &authentication, &DATAGRAM]);
    let told = whole(&frame);
    assert_sound(&told);
    assert_tells(&told, "  ipv6.nxt 0 @20+1");
    assert_tells(&told, "  ipv6.hopopts 2b 00 01 04 00 00 00 00 @54+8");
    assert!(told.lines.iter().any(|line| line.starts_with("  ipv6.routing 3c 02 ") && line.ends_with(" @62+24")));
    assert_tells(&told, "  ipv6.dstopts 33 00 01 04 00 00 00 00 @86+8");
    assert_tells(&told, "UDP @118");
    assert_tells(&told, "data @126+4");
    assert_eq!(told.tracks, ["ethernet", "ipv6", "udp"]);
    assert_eq!(carried(&frame), (Some(17), None));
}

#[test]
fn only_the_first_fragment_goes_on_to_its_protocol() {
    let first = frame(44, &[&[17, 0, 0, 1, 0, 0, 0, 7], &DATAGRAM]);
    let told = whole(&first);
    assert_sound(&told);
    assert_tells(&told, "  ipv6.fraghdr.offset 0 @56+2");
    assert_tells(&told, "  ipv6.fraghdr.more yes @56+2");
    assert_tells(&told, "  ipv6.fraghdr.ident 0x0007 @58+4");
    assert_tells(&told, "UDP @62");
    assert_eq!(carried(&first), (Some(17), Some(0)));

    // 181 units of 8 bytes in the upper 13 bits
    let last = frame(44, &[&[17, 0, 0x05, 0xa8, 0, 0, 0, 7], &DATAGRAM]);
    let told = whole(&last);
    assert_sound(&told);
    assert_tells(&told, "  ipv6.fraghdr.offset 1448 @56+2");
    assert_tells(&told, "  ipv6.fraghdr.more no @56+2");
    assert_tells(&told, "data @62+12");
    assert_eq!(told.tracks, ["ethernet", "ipv6"]);
    assert_eq!(carried(&last), (Some(17), Some(1448)));

    // the options that name the protocol are in the first fragment
    let of_options = frame(44, &[&[60, 0, 0x05, 0xa8, 0, 0, 0, 7], &DATAGRAM]);
    assert_eq!(carried(&of_options), (None, Some(1448)));
}

#[test]
fn nothing_is_read_after_no_next_header() {
    let some = frame(59, &[&[1, 2, 3, 4]]);
    let told = whole(&some);
    assert_sound(&told);
    assert_eq!(told.lines.last().map(String::as_str), Some("data @54+4"));
    assert_eq!(carried(&some), (Some(59), None));
    let mut padded = frame(59, &[]);
    padded.extend([0; 6]);
    assert_tells(&whole(&padded), "  ipv6.dst 2001:db8::2 @38+16");
    assert!(!whole(&padded).lines.iter().any(|line| line.starts_with("data")), "padding is no data");
}

#[test]
fn a_payload_length_of_0_is_accepted() {
    // the jumbo payload option, of 65,556 bytes
    let mut jumbo = frame(0, &[&[17, 0, 0xc2, 4, 0, 1, 0, 0x14], &DATAGRAM]);
    jumbo[18..20].fill(0);
    let told = whole(&jumbo);
    assert_sound(&told);
    assert_tells(&told, "UDP @62");
    let mut offloaded = frame(17, &[&DATAGRAM]);
    offloaded[18..20].fill(0);
    let told = whole(&offloaded);
    assert_sound(&told);
    assert_tells(&told, "UDP @54");
}

#[test]
fn a_chain_that_does_not_end_is_left() {
    let endless = [60, 0, 1, 4, 0, 0, 0, 0].repeat(10);
    let frame = frame(60, &[&endless]);
    let told = whole(&frame);
    // 8 headers of 8 bytes are read
    assert_tells(&told, "! ipv6 @118: too many layers in one another");
    assert_eq!(told.lines.last().map(String::as_str), Some("data @118+16"));
    assert_eq!(carried(&frame), (None, None), "the fixed header stands");
}

#[test]
fn damaged_extension_headers_are_told_where_they_are() {
    // 4 units of 8 bytes, and 8 bytes are there
    let long = whole(&frame(60, &[&[17, 3, 1, 4, 0, 0, 0, 0]]));
    assert_tells(&long, "! ipv6 @62: the frame ends too early");
    assert_eq!(long.tracks, ["ethernet", "ipv6"]);
    let authentication = whole(&frame(51, &[&[17, 0, 0, 0, 0, 0, 0, 0], &DATAGRAM]));
    assert_tells(&authentication, "! ipv6 @55: a length that cannot be");
    let late = whole(&frame(60, &[&[0, 0, 1, 4, 0, 0, 0, 0], &PADDING, &DATAGRAM]));
    assert_tells(&late, "! ipv6 @62: a value the standard does not allow");
    assert_tells(&late, "UDP @70");
}

#[test]
fn a_damaged_or_cut_header_tells_what_was_read() {
    let sound = frame(60, &[&PADDING, &DATAGRAM]);
    let cut = told((LinkType::ETHERNET, &sound[..58], sound.len()));
    assert_tells(&cut, "! ipv6 @58: the capture kept too few bytes of the frame");
    assert_eq!(cut.tracks, ["ethernet", "ipv6"], "the fixed header is whole");
    let cut = told((LinkType::ETHERNET, &sound[..40], sound.len()));
    assert_tells(&cut, "  ipv6.src 2001:db8::1 @22+16");
    assert_eq!(cut.tracks, ["ethernet"], "no item of a header that is not whole");

    let mut other = sound.clone();
    other[14] = 0x40;
    let told = whole(&other);
    assert_tells(&told, "  ipv6.version 4 @14+1");
    assert_tells(&told, "! ipv6 @14: a value the standard does not allow");
    assert_eq!(told.tracks, ["ethernet"]);

    let mut long = sound;
    long[19] += 1;
    let told = whole(&long);
    assert_tells(&told, "! ipv6 @14: a length that cannot be");
    assert_tells(&told, "UDP @62");
}

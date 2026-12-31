//! The network decoder, fed as its host feeds it.

mod tcp;

use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_net::{DECODER, FRAMES};
use sw_net_items::{Connection, Ethernet, Frame, FrameNumber, LinkType, Side, TroubleOwned, Udp};
use ww_api::prelude::{DeserializeShrinkWrap as _, DeserializeShrinkWrapOwned as _, MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_si::{Bytes, Nanos};

/// A frame of a datagram with 1 byte between ports 5000 and 6000 of two addresses, sent by the lower or by the other.
fn datagram(by_lower: bool) -> Vec<u8> {
    let (ports, addresses) = ([[0x13, 0x88], [0x17, 0x70]], [[192, 0, 2, 1], [192, 0, 2, 2]]);
    let (from, to) = if by_lower { (0, 1) } else { (1, 0) };
    let mut frame = vec![2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0];
    frame.extend([0x45, 0, 0, 29, 0, 0, 0, 0, 64, 17, 0, 0]);
    frame.extend(addresses[from]);
    frame.extend(addresses[to]);
    frame.extend(ports[from]);
    frame.extend(ports[to]);
    frame.extend([0, 9, 0, 0, b'x']);
    frame
}

/// What the decoder writes for `frames`, one each microsecond.
fn decode(frames: &[Vec<u8>]) -> Vec<Decoded> {
    let mut decoder = DECODER.make(&DECODER.params().initial).expect("its own parameters");
    let mut written: Vec<Decoded> = Vec::new();
    for (at, data) in (0..).zip(frames) {
        let frame = Frame {
            number: FrameNumber::try_new(at + 1).expect("from 1"),
            link: LinkType::ETHERNET,
            interface: 0,
            timed: true,
            length: Bytes::new(data.len() as u32),
            data: MaxLen::new(RefVec::new_bytes(data)).expect("a short frame"),
            interface_name: None,
            comment: None,
        };
        let mut buffer = [0; 256];
        let item = frame.to_ww_bytes(&mut buffer).expect("a frame");
        let span = Span::at(Nanos::new(at as i64 * 1_000));
        decoder.feed(Input { port: &FRAMES.name, span, item }, &mut written).expect("a frame");
    }
    decoder.finish(&mut written);
    written
}

fn of<'d>(written: &'d [Decoded], port: &str) -> Vec<&'d Decoded> {
    written.iter().filter(|decoded| decoded.port == port).collect()
}

#[test]
fn each_header_goes_to_the_track_of_its_layer_and_names_its_frame() {
    let written = decode(&[datagram(true), datagram(false)]);
    let ethernet = of(&written, "ethernet");
    let frames: Vec<_> = ethernet
        .iter()
        .map(|decoded| Ethernet::from_ww_bytes(&decoded.item).expect("a header").frame.get())
        .collect();
    assert_eq!(frames, [1, 2]);
    let udp = of(&written, "udp");
    let last = Udp::from_ww_bytes(&udp.last().expect("two").item).expect("a header");
    assert_eq!(
        (last.source_port, last.destination_port, last.stream.map(|stream| stream.get())),
        (6000, 5000, Some(0))
    );
    assert_eq!(udp.last().map(|decoded| decoded.span), Some(Span::at(Nanos::new(1_000))), "at the frame's time");
}

#[test]
fn both_ways_between_two_ends_are_one_connection() {
    let written = decode(&[datagram(false), datagram(true), datagram(false)]);
    let [decoded] = of(&written, "connections")[..] else {
        panic!("one connection: {written:?}")
    };
    let connection = Connection::from_ww_bytes(&decoded.item).expect("a connection");
    assert_eq!(
        (connection.a.to_string(), connection.b.to_string()),
        ("192.0.2.1:5000".into(), "192.0.2.2:6000".into())
    );
    assert_eq!(connection.opened_by, Some(Side::B));
    assert_eq!(
        (connection.from_a.packets.get(), connection.from_b.packets.get(), connection.from_b.bytes.get()),
        (1, 2, 2)
    );
    assert_eq!((decoded.span.start.get(), decoded.span.end.get()), (0, 2_000));
}

#[test]
fn a_damaged_frame_gives_a_trouble() {
    let mut frame = datagram(true);
    frame.truncate(30);
    let written = decode(&[frame]);
    let [decoded] = of(&written, "troubles")[..] else {
        panic!("one trouble: {written:?}")
    };
    let trouble = TroubleOwned::from_ww_bytes_owned(&decoded.item).expect("a trouble");
    assert_eq!((trouble.layer.as_str(), trouble.at.get(), trouble.frame.get()), ("ip", 30, 1));
}

#[test]
fn bytes_that_are_no_frame_are_refused() {
    let mut decoder = DECODER.make(&[]).expect("no parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let input = Input { port: &FRAMES.name, span: Span::at(Nanos::new(0)), item: &[] };
    assert_eq!(decoder.feed(input, &mut written), Err(NotAnItem));
    assert!(DECODER.make(&[0xff; 4]).is_err(), "it takes no parameters");
}

//! Lines, trees and filters over frames made of bytes.

mod filter;
mod fuzzed;
mod late;

use sw_net::{Line, fields, tree};
use sw_net_api::PacketRowKind;
use sw_net_items::{Frame, FrameNumber, LinkType};
use ww_api::prelude::{MaxLen, RefVec};
use ww_si::Bytes;

/// A datagram of 4 bytes from 192.0.2.1:5000 to 192.0.2.2:53.
const DATAGRAM: [u8; 46] = [
    2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0, 0x45, 0, 0, 32, 0, 0, 0x40, 0, 64, 17, 0, 0, 192, 0, 2, 1, 192, 0, 2, 2, 0x13, 0x88, 0, 53,
    0, 12, 0, 0, b'p', b'i', b'n', b'g',
];

/// The frame of `data`, as long on the wire as [DATAGRAM].
fn frame(data: &[u8]) -> Frame<'_> {
    Frame {
        number: FrameNumber::try_new(3).expect("from 1"),
        link: LinkType::ETHERNET,
        interface: 0,
        timed: true,
        length: Bytes::new(DATAGRAM.len() as u32),
        data: MaxLen::new(RefVec::new_bytes(data)).expect("a short frame"),
        interface_name: None,
        comment: None,
    }
}

#[test]
fn a_tree_has_each_field_at_its_bytes() {
    let tree = tree(&frame(&DATAGRAM));
    let layers = tree.rows.iter().filter(|row| row.kind == PacketRowKind::Layer);
    let layers: Vec<_> = layers.map(|row| (row.name.as_str().to_owned(), row.at.get(), row.length.get())).collect();
    let expected = [("frame", 0, 46), ("eth", 0, 14), ("ip", 14, 20), ("udp", 34, 8)];
    assert_eq!(layers, expected.map(|(name, at, length)| (name.to_owned(), at, length)));
    let port = tree.rows.iter().find(|row| row.name.as_str() == "udp.dstport").expect("a port");
    assert_eq!((port.depth.get(), port.value.as_str(), port.at.get(), port.length.get()), (1, "53", 36, 2));
    let flag = tree.rows.iter().find(|row| row.name.as_str() == "ip.flags.df").expect("a flag");
    assert_eq!((flag.depth.get(), flag.value.as_str()), (2, "yes"));
    assert_eq!(tree.rows.last().map(|row| (row.kind, row.at.get())), Some((PacketRowKind::Data, 42)));
}

#[test]
fn a_tree_has_the_texts_of_its_frame_only_where_there_are_some() {
    let long = "c".repeat(sw_net_items::COMMENT_MAX);
    let texts = |frame: &Frame<'_>| {
        let rows = tree(frame)
            .rows
            .into_iter()
            .filter(|row| ["frame.interface_name", "frame.comment"].contains(&row.name.as_str()));
        rows.map(|row| (row.depth.get(), row.value.as_str().to_owned())).collect::<Vec<_>>()
    };
    assert_eq!(texts(&frame(&DATAGRAM)), []);
    let noted = Frame {
        interface_name: Some(MaxLen::new("eth0").expect("short")),
        comment: Some(MaxLen::new(long.as_str()).expect("COMMENT_MAX")),
        ..frame(&DATAGRAM)
    };
    assert_eq!(texts(&noted), [(1, "eth0".to_owned()), (1, long.clone())], "the longest is whole");
}

#[test]
fn the_flags_of_tcp_are_one_row_with_its_number_above_each_flag() {
    let (_, syn) = include_bytes!("../../../../../fuzz/corpus/dissect/tcp_syn").split_at(3);
    let tree = tree(&frame(syn));
    let flags = tree.rows.iter().filter(|row| row.name.as_str().starts_with("tcp.flags"));
    let flags: Vec<_> = flags.map(|row| (row.name.as_str(), row.depth.get(), row.value.as_str())).collect();
    let expected = [
        ("tcp.flags", 1, "0x0002"),
        ("tcp.flags.cwr", 2, "no"),
        ("tcp.flags.ece", 2, "no"),
        ("tcp.flags.urg", 2, "no"),
        ("tcp.flags.ack", 2, "no"),
        ("tcp.flags.push", 2, "no"),
        ("tcp.flags.reset", 2, "no"),
        ("tcp.flags.syn", 2, "yes"),
        ("tcp.flags.fin", 2, "no"),
    ];
    assert_eq!(flags, expected);
    let window = tree.rows.iter().find(|row| row.name.as_str() == "tcp.window_size_value").expect("a window");
    assert_eq!(window.depth.get(), 1, "the group ended");
}

#[test]
fn a_cut_frame_shows_what_was_read_and_what_is_missing() {
    let cut = frame(&DATAGRAM[..36]);
    let line = Line::of(&cut);
    assert_eq!((line.source.as_str(), line.protocol.as_str(), line.is_damaged), ("192.0.2.1", "UDP", true));
    let tree = tree(&cut);
    assert!(tree.rows.iter().any(|row| row.name.as_str() == "udp.srcport"), "the field before the cut");
    assert!(tree.rows.iter().any(|row| row.kind == PacketRowKind::Trouble), "{:?}", tree.rows);
}

#[test]
fn the_fields_fit_their_answer_whole() {
    let all = fields();
    let of_connections = ["tcp.stream", "udp.stream"];
    assert_eq!(all.len(), sw_dissect::fields().count() + of_connections.len());
    assert!(of_connections.iter().all(|name| all.iter().any(|told| told.name.as_str() == *name)));
    let named = all.iter().zip(sw_dissect::fields());
    assert!(
        named
            .into_iter()
            .all(|(told, field)| told.name.as_str() == field.name && told.label.as_str() == field.label)
    );
}

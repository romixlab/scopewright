//! Connections of TCP and their states.

use crate::{decode, of};
use sw_decode_api::Decoded;
use sw_decode_net::CONNECTIONS_MAX;
use sw_items::net::{Connection, ConnectionState, Side, Tcp};
use ww_api::prelude::DeserializeShrinkWrap as _;

const FIN: u8 = 0x01;
const SYN: u8 = 0x02;
const RST: u8 = 0x04;
const ACK: u8 = 0x10;

/// A frame of a segment with `flags` and `data` between port 443 of 192.0.2.1 and port 50000 of `other`, which sent it when
/// `by` is [Side::B].
fn segment_with(other: [u8; 4], (by, flags): (Side, u8), data: &[u8]) -> Vec<u8> {
    let ends = [([192, 0, 2, 1], [0x01, 0xbb]), (other, [0xc3, 0x50])];
    let [from, to] = if by == Side::A { ends } else { [ends[1], ends[0]] };
    let mut frame = vec![2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0];
    let length = u8::try_from(40 + data.len()).expect("a short segment");
    frame.extend([0x45, 0, 0, length, 0, 0, 0, 0, 64, 6, 0, 0]);
    frame.extend(from.0);
    frame.extend(to.0);
    frame.extend(from.1);
    frame.extend(to.1);
    frame.extend([0, 0, 0, 1, 0, 0, 0, 1, 0x50, flags, 0xff, 0xff, 0, 0, 0, 0]);
    frame.extend(data);
    frame
}

/// The frames of `segments` without data between 192.0.2.1:443, the end `a`, and 192.0.2.2:50000, the end `b`.
fn frames(segments: &[(Side, u8)]) -> Vec<Vec<u8>> {
    segments.iter().map(|segment| segment_with([192, 0, 2, 2], *segment, &[])).collect()
}

fn connections(written: &[Decoded]) -> Vec<Connection> {
    let connections = of(written, "connections").into_iter();
    connections.map(|decoded| Connection::from_ww_bytes(&decoded.item).expect("a connection")).collect()
}

/// The number of the connection of each segment.
fn streams(written: &[Decoded]) -> Vec<Option<u32>> {
    let headers = of(written, "tcp").into_iter().map(|decoded| Tcp::from_ww_bytes(&decoded.item).expect("a header"));
    headers.map(|header| header.stream.map(|stream| stream.get())).collect()
}

/// Checks the state after each of the `steps`, and that all of them are one connection that `opened_by` opened.
fn check_states(steps: &[(Side, u8, ConnectionState)], opened_by: Option<Side>) {
    let segments: Vec<_> = steps.iter().map(|(by, flags, _)| (*by, *flags)).collect();
    for (at, (.., expected)) in steps.iter().enumerate() {
        let written = decode(&frames(&segments[..=at]));
        let [connection] = connections(&written)[..] else {
            panic!("one connection after step {at}: {written:?}")
        };
        assert_eq!((connection.state, connection.opened_by), (*expected, opened_by), "after step {at}");
    }
}

#[test]
fn a_connection_opens_and_closes_once_both_ends_ended_it() {
    let steps = [
        (Side::B, SYN, ConnectionState::Opening),
        // no answer yet: it asks again, which begins no second connection
        (Side::B, SYN, ConnectionState::Opening),
        (Side::A, SYN | ACK, ConnectionState::Open),
        (Side::B, ACK, ConnectionState::Open),
        (Side::B, FIN | ACK, ConnectionState::Closing),
        // its FIN was lost and is sent again
        (Side::B, FIN | ACK, ConnectionState::Closing),
        (Side::A, ACK, ConnectionState::Closing),
        (Side::A, FIN | ACK, ConnectionState::Closed),
        (Side::B, ACK, ConnectionState::Closed),
        (Side::B, RST, ConnectionState::Closed),
    ];
    check_states(&steps, Some(Side::B));
}

#[test]
fn a_reset_breaks_a_connection_off() {
    let refused = [
        (Side::B, SYN, ConnectionState::Opening),
        (Side::A, RST | ACK, ConnectionState::Reset),
        (Side::A, FIN | ACK, ConnectionState::Reset),
    ];
    check_states(&refused, Some(Side::B));
    let while_closing = [
        (Side::A, SYN, ConnectionState::Opening),
        (Side::B, SYN | ACK, ConnectionState::Open),
        (Side::A, FIN | ACK, ConnectionState::Closing),
        (Side::B, RST, ConnectionState::Reset),
    ];
    check_states(&while_closing, Some(Side::A));
}

#[test]
fn a_capture_that_began_later_knows_who_opened_a_connection_by_the_answer_alone() {
    check_states(&[(Side::A, SYN | ACK, ConnectionState::Open)], Some(Side::B));
    check_states(&[(Side::A, ACK, ConnectionState::Open), (Side::B, ACK, ConnectionState::Open)], None);
    check_states(&[(Side::A, FIN | ACK, ConnectionState::Closing)], None);
    check_states(&[(Side::A, RST, ConnectionState::Reset)], None);
}

#[test]
fn a_connection_on_ends_used_again_is_another_one() {
    let closed = [
        (Side::B, SYN),
        (Side::A, SYN | ACK),
        (Side::B, FIN | ACK),
        (Side::A, FIN | ACK),
        (Side::B, ACK),
    ];
    let reset = [(Side::A, SYN), (Side::B, RST | ACK)];
    let last = [(Side::B, SYN)];
    let written = decode(&frames(&[&closed[..], &reset, &last].concat()));
    assert_eq!(streams(&written), [Some(0), Some(0), Some(0), Some(0), Some(0), Some(1), Some(1), Some(2)]);
    let told: Vec<_> = connections(&written)
        .iter()
        .map(|connection| (connection.stream.get(), connection.opened_by, connection.state))
        .collect();
    let expected = [
        (0, Some(Side::B), ConnectionState::Closed),
        (1, Some(Side::A), ConnectionState::Reset),
        (2, Some(Side::B), ConnectionState::Opening),
    ];
    assert_eq!(told, expected);
    let spans: Vec<_> = of(&written, "connections")
        .iter()
        .map(|decoded| (decoded.span.start.get(), decoded.span.end.get()))
        .collect();
    assert_eq!(spans, [(0, 4_000), (5_000, 6_000), (7_000, 7_000)]);
}

#[test]
fn a_connection_counts_the_data_of_each_end_without_headers_and_padding() {
    let other = [192, 0, 2, 2];
    let mut padded = segment_with(other, (Side::B, ACK), b"abc");
    padded.resize(60, 0);
    let written = decode(&[
        padded,
        segment_with(other, (Side::A, ACK), b"defgh"),
        segment_with(other, (Side::A, ACK), &[]),
    ]);
    let [connection] = connections(&written)[..] else {
        panic!("one connection: {written:?}")
    };
    assert_eq!((connection.from_a.packets.get(), connection.from_a.bytes.get()), (2, 5));
    assert_eq!((connection.from_b.packets.get(), connection.from_b.bytes.get()), (1, 3));
}

#[test]
fn a_segment_past_the_most_connections_has_no_number() {
    let other = |number: usize| {
        let [.., high, low] = number.to_be_bytes();
        [198, 18, high, low]
    };
    let mut frames: Vec<_> = (0..CONNECTIONS_MAX).map(|number| segment_with(other(number), (Side::B, SYN), &[])).collect();
    let after = [
        // one end more than are followed
        (CONNECTIONS_MAX, SYN),
        (CONNECTIONS_MAX, ACK),
        // the first one ends, and its ends are used again
        (0, RST),
        (0, SYN),
        (0, ACK),
        // the second one goes on
        (1, ACK),
    ];
    frames.extend(after.map(|(number, flags)| segment_with(other(number), (Side::B, flags), &[])));
    let written = decode(&frames);
    let streams = streams(&written);
    assert_eq!(streams.get(CONNECTIONS_MAX..), Some(&[None, None, Some(0), None, None, Some(1)][..]));
    assert_eq!(of(&written, "connections").len(), CONNECTIONS_MAX);
}

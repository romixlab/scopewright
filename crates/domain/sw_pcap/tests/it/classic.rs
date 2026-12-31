//! The older format in its finer points (draft-ietf-opsawg-pcap).

use crate::captures::{Capture, classic, cut_anywhere};
use crate::fuzzed::read;
use crate::made::Order;
use crate::packet;

#[test]
fn both_byte_orders_and_resolutions_give_every_packet() {
    for Capture { name, file, packets, .. } in classic() {
        assert_eq!(read(&file), (packets, None), "{name}");
    }
}

#[test]
fn the_reserved_fields_are_not_heeded() {
    let order = Order::BIG;
    let mut file = order.pcap(0xa1b2_c3d4, 1);
    // an old writer's time zone of an hour, and its accuracy
    file.splice(8..16, order.all(&[3_600, 6]));
    file.extend(order.record((1, 2), 1, b"a"));
    assert_eq!(read(&file), (vec![packet(0, Some(1_000_002_000), b"a")], None));
}

#[test]
fn a_fraction_of_more_than_a_second_counts_on() {
    let order = Order::LITTLE;
    let file = [order.pcap(0xa1b2_c3d4, 1), order.record((1, u32::MAX), 1, b"a")].concat();
    // 1 s and 4,294,967,295 us
    assert_eq!(read(&file), (vec![packet(0, Some(4_295_967_295_000), b"a")], None));
}

#[test]
fn a_length_on_the_wire_below_the_bytes_kept_is_theirs() {
    let order = Order::LITTLE;
    let file = [order.pcap(0xa1b2_c3d4, 1), order.record((1, 0), 0, b"abc")].concat();
    assert_eq!(read(&file), (vec![packet(0, Some(1_000_000_000), b"abc")], None));
}

#[test]
fn a_file_cut_anywhere_gives_the_packets_that_are_whole() {
    let order = Order::LITTLE;
    let file = [
        order.pcap(0xa1b2_c3d4, 1),
        order.record((1, 0), 3, b"abc"),
        order.record((2, 0), 2, b"de"),
    ]
    .concat();
    // the ends of the header and of the packets: 24, 16 + 3 and 16 + 2 bytes
    assert_eq!(file.len(), 61);
    cut_anywhere(&file, &[(24, false), (43, true), (61, true)]);
}

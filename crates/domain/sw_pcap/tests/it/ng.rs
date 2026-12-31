//! The newer format in its finer points (draft-ietf-opsawg-pcapng).

use crate::captures::{self, Capture};
use crate::fuzzed::read;
use crate::made::Order;
use crate::packet;
use sw_pcap::{BLOCK_MAX, COMMENT_MAX, Interface, NAME_MAX, PcapError, Reader, Step, Text};

/// Reads `capture` and compares it with what is in it.
fn check(capture: Capture) {
    let Capture { name, file, packets, is_cut, .. } = capture;
    let (read, error) = read(&file);
    assert_eq!(read, packets, "{name}");
    assert_eq!(matches!(error, Some(PcapError::Cut { .. })), is_cut, "{name}: {error:?}");
    assert_eq!(error.is_some(), is_cut, "{name}: {error:?}");
}

/// The reader after all of `file`.
fn read_whole(file: &[u8]) -> Reader {
    let mut reader = Reader::default();
    reader.feed(file);
    reader.end();
    while let Ok(Step::Packet(_)) = reader.step() {}
    reader
}

/// The time of a packet of `steps` on an interface with `options`.
fn time(options: &[(u16, &[u8])], steps: u64) -> Option<i64> {
    let order = Order::LITTLE;
    let file = [order.section(), order.interface(1, 0, options), order.packet((0, steps), 1, b"a")].concat();
    let (packets, error) = read(&file);
    assert_eq!(error, None);
    packets.first().expect("a packet").time
}

/// The name of an interface whose block says `text`.
fn name(text: &[u8]) -> Option<Text> {
    let order = Order::LITTLE;
    let reader = read_whole(&[order.section(), order.interface(1, 0, &[(2, text)])].concat());
    let [Interface { name, .. }] = reader.interfaces() else {
        panic!("one interface")
    };
    name.clone()
}

#[test]
fn a_section_alone_is_known_in_both_byte_orders() {
    for order in [Order::BIG, Order::LITTLE] {
        let file = order.section();
        assert_eq!(read(&file), (vec![], None));
        assert_eq!(read_whole(&file).unknown_sections().get(), 0);
    }
}

#[test]
fn times_of_any_resolution_are_read() {
    check(captures::resolutions());
}

#[test]
fn an_offset_is_added_in_seconds() {
    check(captures::offsets());
}

#[test]
fn simple_and_obsolete_packets_are_read() {
    check(captures::kinds());
}

#[test]
fn each_section_has_its_byte_order_and_counts_its_interfaces_from_0() {
    check(captures::sections());
}

#[test]
fn blocks_that_are_no_packets_are_passed_over_by_their_length() {
    check(captures::unknown_blocks());
}

#[test]
fn a_file_cut_in_a_block_gives_the_packets_before_it() {
    check(captures::cut());
}

#[test]
fn a_resolution_finer_than_a_u64_counts_is_read() {
    let half = Some(500_000_000);
    assert_eq!(time(&[(9, &[0x80 | 63])], 1 << 62), half);
    assert_eq!(time(&[(9, &[0x80 | 64])], 1 << 63), half);
    assert_eq!(time(&[(9, &[19])], 5_000_000_000_000_000_000), half);
    // 2^64 steps of 10^-20 s are 0.18 s
    assert_eq!(time(&[(9, &[20])], u64::MAX), Some(184_467_440));
    // every step a file can hold is less than 1 ns
    for resolution in [38, 39, 127, 0xff] {
        let options: [(u16, &[u8]); 2] = [(9, &[resolution]), (14, &100_u64.to_le_bytes())];
        assert_eq!(time(&options, u64::MAX), Some(100_000_000_000), "resolution {resolution:#x}");
    }
}

#[test]
fn a_time_past_what_nanoseconds_reach_is_none() {
    let nanos: (u16, &[u8]) = (9, &[9]);
    let seconds: (u16, &[u8]) = (9, &[0]);
    assert_eq!(time(&[nanos], i64::MAX as u64), Some(i64::MAX));
    assert_eq!(time(&[nanos], i64::MAX as u64 + 1), None);
    assert_eq!(time(&[seconds], u64::MAX), None);
    assert_eq!(time(&[seconds, (14, &i64::MAX.to_le_bytes())], u64::MAX), None);
    assert_eq!(time(&[seconds, (14, &i64::MIN.to_le_bytes())], 0), None);
    // the sum counts, not what is added
    let back = (-8_300_000_000_i64).to_le_bytes();
    assert_eq!(time(&[seconds, (14, &back)], 10_000_000_000), Some(1_700_000_000_000_000_000));
    assert_eq!(time(&[nanos, (14, &(-1_i64).to_le_bytes())], 1), Some(-999_999_999), "before 1970");
}

#[test]
fn a_section_of_an_unknown_version_is_passed_over_and_counted() {
    let (big, little) = (Order::BIG, Order::LITTLE);
    let of = |order: Order, version, data: &[u8]| {
        [
            order.section_of(version),
            order.interface(1, 0, &[(9, &[0])]),
            order.packet((0, 1), 1, data),
        ]
        .concat()
    };
    let file = [
        of(little, (1, 1), b"a"),
        of(big, (1, 0), b"b"),
        of(big, (2, 0), b"c"),
        // some writers call 1.0 so
        of(little, (1, 2), b"d"),
    ]
    .concat();
    let second = Some(1_000_000_000);
    assert_eq!(read(&file), (vec![packet(0, second, b"b"), packet(1, second, b"d")], None));
    assert_eq!(read_whole(&file).unknown_sections().get(), 2);
}

#[test]
fn a_name_ends_at_a_zero_byte_and_is_cut_between_letters() {
    let whole = |kept: &str| Some(Text { kept: kept.to_owned(), is_cut: false });
    assert_eq!(name(b"eth0\0\0rest"), whole("eth0"));
    assert_eq!(name(b""), None, "an empty name is none");
    assert_eq!(name(b"\xff0"), whole("\u{fffd}0"), "bytes that are no text");
    let long = format!("a{}", "\u{e9}".repeat(NAME_MAX));
    let Text { kept, is_cut } = name(long.as_bytes()).expect("a name");
    assert!(is_cut, "it says so");
    assert_eq!(kept.len(), NAME_MAX - 1, "a letter of 2 bytes has no room in the last one");
    assert!(long.starts_with(&kept), "{kept}");
}

/// The texts of the first packet of `file`: the name of its interface and its comment.
fn texts(file: &[u8]) -> (Option<String>, Option<Text>) {
    let mut reader = Reader::default();
    reader.feed(file);
    let Ok(Step::Packet(packet)) = reader.step() else {
        panic!("a packet")
    };
    (packet.interface_name.map(str::to_owned), packet.comment)
}

/// A packet's block of type `kind` with `options` behind its 5 bytes.
fn with_options(order: Order, kind: u32, options: &[(u16, &[u8])]) -> Vec<u8> {
    let mut body = [order.all(&[0, 0, 1, 5, 5]).as_slice(), b"hello\0\0\0"].concat();
    for (option, value) in options {
        body.extend([order.u16(*option), order.u16(value.len() as u16)].concat());
        body.extend(*value);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    order.block(kind, &body)
}

#[test]
fn a_packet_has_the_name_of_its_interface_and_its_comments_a_line_each() {
    let whole = |kept: &str| Some(Text { kept: kept.to_owned(), is_cut: false });
    for order in [Order::BIG, Order::LITTLE] {
        let head = [
            order.section(),
            order.interface(1, 0, &[(1, b"noted"), (2, b"eth0"), (3, b"a port")]),
        ]
        .concat();
        // option 2 of a packet is its flags; both types of a packet's block have options
        let options: [(u16, &[u8]); 4] = [(1, b"first"), (2, &[0; 4]), (1, b""), (1, b"second")];
        for kind in [2, 6] {
            let file = [head.clone(), with_options(order, kind, &options)].concat();
            assert_eq!(texts(&file), (Some("eth0".to_owned()), whole("first\nsecond")), "block {kind}");
        }
        let reader = read_whole(&head);
        let [interface] = reader.interfaces() else {
            panic!("one interface")
        };
        assert_eq!((&interface.description, &interface.comment), (&whole("a port"), &whole("noted")));

        let long = "\u{e9}".repeat(COMMENT_MAX);
        let file = [head.clone(), with_options(order, 6, &[(1, b"a"), (1, long.as_bytes()), (1, b"b")])].concat();
        let comment = texts(&file).1.expect("a comment");
        assert_eq!((comment.kept.len(), comment.is_cut), (COMMENT_MAX, true), "between two letters");

        // what follows a packet's bytes in a simple block is no option
        let simple = [order.u32(5).as_slice(), b"hello\0\0\0"].concat();
        assert_eq!(texts(&[head, order.block(3, &simple)].concat()), (Some("eth0".to_owned()), None));
    }
}

#[test]
fn an_option_longer_than_the_block_of_its_packet_leaves_the_packet() {
    let order = Order::LITTLE;
    let mut body = [order.all(&[0, 0, 1, 4, 4]).as_slice(), b"abcd"].concat();
    body.extend([order.u16(1), order.u16(400)].concat());
    let file = [order.section(), order.interface(1, 0, &[]), order.block(6, &body)].concat();
    assert_eq!(read(&file), (vec![packet(0, Some(1_000), b"abcd")], None));
    assert_eq!(texts(&file), (None, None));
}

#[test]
fn options_need_no_end_and_must_lie_in_their_block() {
    let order = Order::LITTLE;
    // link type 1, no limit, then an option of 1 byte and no end of the options
    let mut body = order.all(&[1, 0]);
    body.extend([order.u16(9), order.u16(1)].concat());
    body.extend([0, 0, 0, 0]);
    let file = [order.section(), order.block(1, &body), order.packet((0, 1), 1, b"a")].concat();
    assert_eq!(read(&file), (vec![packet(0, Some(1_000_000_000), b"a")], None));

    let mut body = order.all(&[1, 0]);
    body.extend([order.u16(2), order.u16(5)].concat());
    body.extend(b"eth0");
    let (_, error) = read(&[order.section(), order.block(1, &body)].concat());
    assert!(matches!(error, Some(PcapError::Damaged { at, .. }) if at.get() == 28), "{error:?}");
}

#[test]
fn a_length_no_block_has_is_damage_whatever_the_block_is() {
    let order = Order::LITTLE;
    let head = [order.section(), order.interface(1, 0, &[]), order.packet((0, 1), 1, b"a")].concat();
    // of a packet, of a block nobody knows and of a section
    for kind in [6, 0xf00d_0001, 0x0a0d_0d0a] {
        for total in [0, 4, 8, 11, 13, 34, 35, u32::MAX] {
            let block = order.all(&[kind, total, 0x1a2b_3c4d, 1, 0, 0, 0, 0, 0, total]);
            let (packets, error) = read(&[head.clone(), block].concat());
            assert_eq!(packets.len(), 1, "block {kind:#x} of {total} bytes");
            let is_told = matches!(error, Some(PcapError::Damaged { at, .. }) if at.get() == head.len() as u64);
            assert!(is_told, "block {kind:#x} of {total} bytes: {error:?}");
        }
    }
}

#[test]
fn a_block_whose_two_lengths_differ_is_damage() {
    let order = Order::LITTLE;
    let mut last = order.packet((0, 1), 1, b"a");
    let end = last.len() - 4;
    last.splice(end.., order.u32(40));
    let (packets, error) = read(&[order.section(), order.interface(1, 0, &[]), last].concat());
    assert!(packets.is_empty(), "{packets:?}");
    assert!(matches!(error, Some(PcapError::Damaged { .. })), "{error:?}");
}

#[test]
fn a_length_only_claimed_ends_the_read() {
    let order = Order::LITTLE;
    let head = [order.section(), order.interface(1, 0, &[])].concat();
    let at_head = |at: ww_si::Bytes<u64>| at.get() == head.len() as u64;
    let with = |block: Vec<u8>| read(&[head.clone(), block].concat()).1;

    let long = with(order.all(&[6, BLOCK_MAX as u32 + 16]));
    assert!(matches!(long, Some(PcapError::TooLong { at }) if at_head(at)), "{long:?}");
    // a block nobody knows is passed over, however long it is
    let unknown = with(order.all(&[0xf00d_0001, u32::MAX - 3, 0]));
    assert!(matches!(unknown, Some(PcapError::Cut { at }) if at_head(at)), "{unknown:?}");
    // a packet of 100 bytes in a block with room for 4
    let packet = with(order.block(6, &order.all(&[0, 0, 1, 100, 100, 0])));
    assert!(matches!(packet, Some(PcapError::Damaged { at, .. }) if at_head(at)), "{packet:?}");
    let simple = with(order.block(3, &order.all(&[100, 0])));
    assert!(matches!(simple, Some(PcapError::Damaged { at, .. }) if at_head(at)), "{simple:?}");
}

#[test]
fn a_length_on_the_wire_below_the_bytes_kept_is_theirs() {
    let order = Order::BIG;
    let file = [order.section(), order.interface(1, 0, &[]), order.packet((0, 1), 0, b"abc")].concat();
    assert_eq!(read(&file), (vec![packet(0, Some(1_000), b"abc")], None));
}

#[test]
fn a_file_cut_anywhere_gives_the_packets_that_are_whole() {
    let order = Order::BIG;
    let blocks = [
        (order.section(), false),
        (order.interface(1, 0, &[]), false),
        (order.packet((0, 1), 3, b"abc"), true),
        (order.block(0xf00d_0001, &[0; 40]), false),
        (order.simple_packet(2, b"de"), true),
    ];
    let (mut file, mut ends) = (Vec::new(), Vec::new());
    for (block, is_packet) in blocks {
        file.extend(block);
        ends.push((file.len(), is_packet));
    }
    captures::cut_anywhere(&file, &ends);
}

/// What each packet of `file` says of losses before it, and how many each interface lost.
fn losses(file: &[u8]) -> (Vec<Option<u64>>, Vec<u64>) {
    let mut reader = Reader::default();
    reader.feed(file);
    reader.end();
    let mut lost = Vec::new();
    while let Ok(Step::Packet(packet)) = reader.step() {
        lost.push(packet.lost.map(|lost| lost.get()));
    }
    (lost, reader.interfaces().iter().map(|interface| interface.lost.get()).collect())
}

/// The options `options` as the end of a block.
fn options(order: Order, options: &[(u16, u64)]) -> Vec<u8> {
    let one = |(kind, value): &(u16, u64)| {
        let bytes = order.u32((value >> 32) as u32).into_iter().chain(order.u32(*value as u32));
        let bytes: Vec<_> = if order.u16(1) == [0, 1] {
            bytes.collect()
        } else {
            value.to_le_bytes().to_vec()
        };
        [order.u16(*kind).as_slice(), &order.u16(8), &bytes].concat()
    };
    options.iter().flat_map(one).collect()
}

#[test]
fn packets_lost_are_told_where_they_are_missing_and_in_sum() {
    for order in [Order::BIG, Order::LITTLE] {
        let packet = |interface: u32, lost: &[(u16, u64)]| {
            let head = order.all(&[interface, 0, 9, 1, 1]);
            order.block(6, &[head.as_slice(), &[7, 0, 0, 0], &options(order, lost)].concat())
        };
        let statistics =
            |interface, lost: &[(u16, u64)]| order.block(5, &[order.all(&[interface, 0, 9]).as_slice(), &options(order, lost)].concat());
        let [one, two] = [order.interface(1, 0, &[]), order.interface(1, 0, &[])];
        let told = [packet(0, &[(4, 3)]), packet(1, &[]), packet(0, &[(4, 0)]), packet(0, &[(4, 2)])].concat();
        let start = [order.section(), one, two].concat();
        let packets = vec![Some(3), None, Some(0), Some(2)];
        assert_eq!(losses(&[start.clone(), told.clone()].concat()), (packets.clone(), vec![5, 0]));
        // the statistics count from the start: 5 of the 9 were told before, and nothing told of the second one's
        let sums = [
            statistics(0, &[(4, 100), (5, 8), (7, 1)]),
            statistics(1, &[(5, 4)]),
            statistics(2, &[(5, 4)]),
        ]
        .concat();
        assert_eq!(losses(&[start.clone(), told, sums].concat()), (packets, vec![9, 4]));
        // two losses past the greatest number, and statistics that are cut
        let many = [packet(0, &[(4, u64::MAX)]), packet(0, &[(4, 1)]), order.block(5, &order.u32(0))].concat();
        assert_eq!(losses(&[start, many].concat()), (vec![Some(u64::MAX), Some(1)], vec![u64::MAX, 0]));
    }
}

#[test]
fn an_obsolete_packet_tells_its_losses_unless_nobody_counted() {
    let order = Order::LITTLE;
    let packet = |lost: u16| {
        let head = [order.u16(0), order.u16(lost)].concat();
        order.block(2, &[head.as_slice(), &order.all(&[0, 9, 1, 1]), &[7, 0, 0, 0]].concat())
    };
    let file = [order.section(), order.interface(1, 0, &[]), packet(6), packet(u16::MAX)].concat();
    assert_eq!(losses(&file), (vec![Some(6), None], vec![6]));
}

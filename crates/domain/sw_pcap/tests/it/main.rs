//! Captures of both formats, read as an import reads them.

mod captures;
mod classic;
mod corpus;
mod fuzzed;
mod made;
mod ng;
mod oracle;

use fuzzed::{Read, read};
use made::Order;
use sw_pcap::{BLOCK_MAX, LinkType, PcapError, Reader, Step};

fn packet(interface: u32, time: Option<i64>, data: &[u8]) -> Read {
    Read {
        link: LinkType::ETHERNET,
        interface,
        time,
        length: data.len() as u32,
        data: data.to_vec(),
    }
}

#[test]
fn a_pcap_reads_alike_in_both_byte_orders_and_resolutions() {
    for order in [Order::BIG, Order::LITTLE] {
        for (magic, fraction) in [(0xa1b2_c3d4, 5), (0xa1b2_3c4d, 5_000)] {
            let file = [
                order.pcap(magic, 1),
                order.record((1_700_000_000, fraction), 3, b"abc"),
                order.record((1_700_000_001, 0), 0, b""),
            ];
            let (packets, error) = read(&file.concat());
            assert!(error.is_none(), "{error:?}");
            let expected = [
                packet(0, Some(1_700_000_000_000_005_000), b"abc"),
                packet(0, Some(1_700_000_001_000_000_000), b""),
            ];
            assert_eq!(packets, expected);
        }
    }
}

#[test]
fn a_packet_the_capture_cut_keeps_its_length_on_the_wire() {
    let order = Order::LITTLE;
    let file = [order.pcap(0xa1b2_c3d4, 0xf000_0001), order.record((1, 0), 1_514, b"abcd")].concat();
    let (packets, _) = read(&file);
    let first = packets.first().expect("a packet");
    assert_eq!((first.length, first.data.len()), (1_514, 4));
    assert_eq!(first.link, LinkType::ETHERNET, "the upper bits of the link type say something else");
}

#[test]
fn sections_and_interfaces_of_a_pcapng_have_their_own_order_and_clock() {
    let (big, little) = (Order::BIG, Order::LITTLE);
    let file = [
        little.section(),
        little.interface(1, 0, &[(2, b"eth0"), (9, &[9])]),
        little.interface(227, 0, &[(9, &[0x80 | 10]), (14, &100_u64.to_le_bytes())]),
        little.packet((0, 1_700_000_000_000_000_007), 3, b"abc"),
        // a block no reader knows
        little.block(0xbad, b"else"),
        little.packet((1, 512), 2, b"de"),
        big.section(),
        big.interface(1, 2, &[]),
        big.packet((0, 3), 1, b"f"),
        big.block(3, &[big.u32(5).as_slice(), b"gh"].concat()),
    ];
    let (packets, error) = read(&file.concat());
    assert!(error.is_none(), "{error:?}");
    let can = Read {
        link: LinkType::CAN_SOCKETCAN,
        ..packet(1, Some(100_500_000_000), b"de")
    };
    let simple = Read { length: 5, ..packet(2, None, b"gh") };
    let expected = [
        packet(0, Some(1_700_000_000_000_000_007), b"abc"),
        can,
        packet(2, Some(3_000), b"f"),
        simple,
    ];
    assert_eq!(packets, expected);
}

#[test]
fn an_interface_keeps_its_name() {
    let order = Order::LITTLE;
    let file = [order.section(), order.interface(1, 0, &[(2, b"eth0")])].concat();
    let mut reader = Reader::default();
    reader.feed(&file);
    assert_eq!(reader.step(), Ok(Step::Hungry), "no packet");
    let names: Vec<_> = reader
        .interfaces()
        .iter()
        .map(|interface| interface.name.as_ref().map(|name| name.kept.as_str()))
        .collect();
    assert_eq!(names, [Some("eth0")]);
}

#[test]
fn a_file_cut_within_a_packet_gives_those_before_it() {
    let order = Order::LITTLE;
    let classic = [
        order.pcap(0xa1b2_c3d4, 1),
        order.record((1, 0), 3, b"abc"),
        order.record((2, 0), 3, b"def"),
    ]
    .concat();
    let ng = [
        order.section(),
        order.interface(1, 0, &[]),
        order.packet((0, 1), 3, b"abc"),
        order.packet((0, 2), 3, b"def"),
    ]
    .concat();
    for file in [classic, ng] {
        let (packets, error) = read(file.get(..file.len() - 1).expect("bytes"));
        assert_eq!(packets.len(), 1);
        assert!(matches!(error, Some(PcapError::Cut { .. })), "{error:?}");
    }
}

#[test]
fn a_length_that_cannot_be_ends_the_read_without_the_memory_for_it() {
    let order = Order::LITTLE;
    let long = order.all(&[1, 0, BLOCK_MAX as u32 + 1, 60]);
    let (_, error) = read(&[order.pcap(0xa1b2_c3d4, 1), long].concat());
    assert!(matches!(error, Some(PcapError::TooLong { at }) if at.get() == 24), "{error:?}");
    let short = order.all(&[6, 8, 8]);
    let (_, error) = read(&[order.section(), short].concat());
    assert!(matches!(error, Some(PcapError::Damaged { .. })), "{error:?}");
}

#[test]
fn a_packet_of_an_unknown_interface_is_damage() {
    let order = Order::LITTLE;
    let file = [
        order.section(),
        order.interface(1, 0, &[]),
        order.section(),
        order.packet((0, 1), 1, b"a"),
    ]
    .concat();
    let (packets, error) = read(&file);
    assert!(packets.is_empty(), "the interfaces of a section end with it");
    assert!(matches!(error, Some(PcapError::Damaged { .. })), "{error:?}");
}

#[test]
fn other_files_are_no_capture() {
    for file in [b"".as_slice(), b"RIF", b"RIFF....WAVE", &[0x1f, 0x8b, 8, 0]] {
        assert!(matches!(read(file).1, Some(PcapError::NotACapture)), "{file:?}");
    }
}

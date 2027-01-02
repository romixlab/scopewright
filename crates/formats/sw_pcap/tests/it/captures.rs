//! Captures with what is in them, worked out by hand: the tests of the reader and those against tshark read the same.

use crate::fuzzed::{Read, read};
use crate::made::Order;
use sw_pcap::{LinkType, PcapError};

/// Seconds from 1970 to 14 Nov 2023, 22:13:20 UTC.
const WHEN: u64 = 1_700_000_000;
/// The same in nanoseconds.
const WHEN_NANOS: i64 = 1_700_000_000_000_000_000;

/// A capture and what is in it.
pub struct Capture {
    pub name: String,
    pub file: Vec<u8>,
    pub packets: Vec<Read>,
    /// The file ends within a packet.
    pub is_cut: bool,
    /// The file has one section: a program that counts the interfaces of each section from 0 counts as the reader does.
    pub is_one_section: bool,
}

impl Capture {
    fn new(name: &str, blocks: &[Vec<u8>], packets: Vec<Read>) -> Self {
        Self {
            name: name.to_owned(),
            file: blocks.concat(),
            packets,
            is_cut: false,
            is_one_section: true,
        }
    }
}

/// An Ethernet frame of an EtherType for experiments that carries `data`.
pub fn frame(data: &[u8]) -> Vec<u8> {
    let mut frame = vec![2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 0x88, 0xb5];
    frame.extend(data);
    frame
}

/// The packet that is the whole of `frame`.
fn whole((interface, time): (u32, Option<i64>), frame: Vec<u8>) -> Read {
    Read {
        link: LinkType::ETHERNET,
        interface,
        time,
        length: frame.len() as u32,
        data: frame,
    }
}

/// Every capture.
pub fn all() -> Vec<Capture> {
    let mut all = classic();
    all.extend([resolutions(), offsets(), kinds(), sections(), unknown_blocks(), cut()]);
    all
}

/// The older format in both byte orders, with times in microseconds and in nanoseconds.
pub fn classic() -> Vec<Capture> {
    let formats = [
        ("micros", 0xa1b2_c3d4, 999_999, 999_999_000),
        ("nanos", 0xa1b2_3c4d, 999_999_999, 999_999_999),
    ];
    let of = |(end, order): (&str, Order)| {
        formats.map(|(unit, magic, last, last_nanos)| {
            let part = Read {
                length: 1_514,
                ..whole((0, Some(WHEN_NANOS + last_nanos)), frame(b"cut"))
            };
            let blocks = [
                order.pcap(magic, 1),
                order.record((WHEN as u32, 0), 18, &frame(b"abcd")),
                // not padded to 4 bytes
                order.record((WHEN as u32, last), 1_514, &frame(b"cut")),
                // the last second the format counts: 7 Feb 2106, 06:28:15 UTC
                order.record((u32::MAX, 1), 15, &frame(b"e")),
            ];
            let step = if unit == "micros" { 1_000 } else { 1 };
            let packets = vec![
                whole((0, Some(WHEN_NANOS)), frame(b"abcd")),
                part,
                whole((0, Some(4_294_967_295_000_000_000 + step)), frame(b"e")),
            ];
            Capture::new(&format!("classic_{unit}_{end}"), &blocks, packets)
        })
    };
    [("big", Order::BIG), ("little", Order::LITTLE)].into_iter().flat_map(of).collect()
}

/// An interface for each resolution of times, by powers of 10 and of 2, with a packet of each.
pub fn resolutions() -> Capture {
    let order = Order::LITTLE;
    let cases: [(Option<u8>, u64, i64); 8] = [
        // none said: microseconds
        (None, WHEN * 1_000_000 + 5, WHEN_NANOS + 5_000),
        (Some(0), WHEN, WHEN_NANOS),
        (Some(3), WHEN * 1_000 + 123, WHEN_NANOS + 123_000_000),
        (Some(6), WHEN * 1_000_000 + 7, WHEN_NANOS + 7_000),
        (Some(9), WHEN * 1_000_000_000 + 9, WHEN_NANOS + 9),
        // 1.500000000999 s, of which the part below 1 ns is left out
        (Some(12), 1_500_000_000_999, 1_500_000_000),
        (Some(0x80 | 10), WHEN * 1_024 + 512, WHEN_NANOS + 500_000_000),
        (Some(0x80 | 32), (WHEN << 32) + (1 << 30), WHEN_NANOS + 250_000_000),
    ];
    let mut blocks = vec![order.section()];
    blocks.extend(cases.iter().map(|(resolution, ..)| match resolution {
        Some(resolution) => order.interface(1, 0, &[(9, &[*resolution])]),
        None => order.interface(1, 0, &[]),
    }));
    let mut packets = Vec::new();
    for (interface, (_, steps, nanos)) in (0..).zip(cases) {
        let data = frame(&[interface as u8]);
        blocks.push(order.packet((interface, steps), 15, &data));
        packets.push(whole((interface, Some(nanos)), data));
    }
    Capture::new("resolutions", &blocks, packets)
}

/// Interfaces whose times count from another moment than 1970, in seconds whatever their resolution.
pub fn offsets() -> Capture {
    let order = Order::BIG;
    let later = 1_600_000_000_i64.to_be_bytes();
    let earlier = (-100_i64).to_be_bytes();
    let blocks = [
        order.section(),
        order.interface(1, 0, &[(14, &later)]),
        // the offset before the resolution
        order.interface(1, 0, &[(14, &earlier), (9, &[3])]),
        order.packet((0, 100_000_000 * 1_000_000), 15, &frame(b"a")),
        order.packet((1, (WHEN + 100) * 1_000 + 1), 15, &frame(b"b")),
    ];
    let packets = vec![
        whole((0, Some(WHEN_NANOS)), frame(b"a")),
        whole((1, Some(WHEN_NANOS + 1_000_000)), frame(b"b")),
    ];
    Capture::new("offsets", &blocks, packets)
}

/// The three kinds of blocks a packet comes in. The first interface keeps 20 bytes of a packet.
pub fn kinds() -> Capture {
    let order = Order::LITTLE;
    let long = frame(b"0123456789");
    let kept = long.get(..20).expect("bytes").to_vec();
    let blocks = [
        order.section(),
        order.interface(1, 20, &[]),
        order.interface(1, 0, &[(9, &[9])]),
        order.old_packet((1, WHEN * 1_000_000_000 + 1), 15, &frame(b"a")),
        order.simple_packet(24, &kept),
        order.simple_packet(17, &frame(b"abc")),
        order.packet((0, WHEN * 1_000_000), 24, &kept),
    ];
    let cut = |time| Read { length: 24, ..whole((0, time), kept.clone()) };
    let packets = vec![
        whole((1, Some(WHEN_NANOS + 1)), frame(b"a")),
        cut(None),
        whole((0, None), frame(b"abc")),
        cut(Some(WHEN_NANOS)),
    ];
    Capture::new("kinds", &blocks, packets)
}

/// Three sections in two byte orders, each with interfaces of its own that count from 0.
pub fn sections() -> Capture {
    let (big, little) = (Order::BIG, Order::LITTLE);
    let blocks = [
        big.section(),
        big.interface(1, 0, &[(9, &[9])]),
        big.interface(1, 0, &[(9, &[0])]),
        big.packet((1, WHEN), 15, &frame(b"a")),
        little.section(),
        little.interface(1, 0, &[(9, &[3])]),
        little.packet((0, WHEN * 1_000), 15, &frame(b"b")),
        big.section(),
        big.interface(1, 0, &[]),
        big.packet((0, WHEN * 1_000_000), 15, &frame(b"c")),
        // an interface may come after packets
        big.interface(1, 0, &[(9, &[0])]),
        big.packet((1, WHEN), 15, &frame(b"d")),
    ];
    let packets = [(1, b"a"), (2, b"b"), (3, b"c"), (4, b"d")];
    let packets = packets.map(|(interface, data)| whole((interface, Some(WHEN_NANOS)), frame(data)));
    Capture {
        is_one_section: false,
        ..Capture::new("sections", &blocks, packets.to_vec())
    }
}

/// Blocks that are no packets around those that are.
pub fn unknown_blocks() -> Capture {
    let order = Order::LITTLE;
    let blocks = [
        order.section(),
        // names of addresses, of which there are none
        order.block(4, &order.all(&[0])),
        order.interface(1, 0, &[(1, b"a comment"), (2, b"eth0")]),
        // a block of a vendor: the number that IANA keeps for examples (RFC 5612), and data
        order.block(0xbad, &order.all(&[32_473, 1, 2, 3])),
        order.packet((0, WHEN * 1_000_000), 15, &frame(b"a")),
        // a type for local use, without a body and with a long one
        order.block(0xf00d_0001, &[]),
        order.block(0xf00d_0001, &[6; 1_000]),
        // counts of an interface
        order.block(5, &order.all(&[0, 0, 0])),
        order.packet((0, WHEN * 1_000_000 + 1), 15, &frame(b"b")),
    ];
    let packets = vec![
        whole((0, Some(WHEN_NANOS)), frame(b"a")),
        whole((0, Some(WHEN_NANOS + 1_000)), frame(b"b")),
    ];
    Capture::new("unknown_blocks", &blocks, packets)
}

/// A file that ends in the middle of its second packet.
pub fn cut() -> Capture {
    let order = Order::LITTLE;
    let mut second = order.packet((0, WHEN * 1_000_000 + 1), 15, &frame(b"b"));
    second.truncate(second.len() / 2);
    let blocks = [
        order.section(),
        order.interface(1, 0, &[]),
        order.packet((0, WHEN * 1_000_000), 15, &frame(b"a")),
        second,
    ];
    Capture {
        is_cut: true,
        ..Capture::new("cut", &blocks, vec![whole((0, Some(WHEN_NANOS)), frame(b"a"))])
    }
}

/// Reads `file` cut after each of its bytes from the fourth on. `ends` has where each of its parts ends and whether it
/// is a packet: the packets that are whole are read, and a cut within a part is told with where the part begins.
pub fn cut_anywhere(file: &[u8], ends: &[(usize, bool)]) {
    for length in 4..=file.len() {
        let (packets, error) = read(file.get(..length).expect("bytes"));
        let whole = ends.iter().filter(|(end, is_packet)| *is_packet && *end <= length).count();
        assert_eq!(packets.len(), whole, "{length} bytes");
        let begins = ends.iter().map(|(end, _)| *end).filter(|end| *end <= length).max().unwrap_or(0);
        let told = match error {
            None => length,
            Some(PcapError::Cut { at }) => at.get() as usize,
            Some(error) => panic!("{length} bytes: {error}"),
        };
        assert_eq!(told, begins, "{length} bytes: {error:?}");
        assert_eq!(error.is_none(), begins == length, "{length} bytes: {error:?}");
    }
}

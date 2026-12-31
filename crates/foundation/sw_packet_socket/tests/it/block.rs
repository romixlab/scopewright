//! Blocks of the ring made by hand: whole ones, and ones whose lengths and offsets lie.

use crate::fuzzed::check;
use sw_packet_socket::{Broken, Frame, Frames, VlanTag};
use ww_si::{Bytes, Nanos};

/// Bytes of a block's head, and of a packet's.
const BLOCK_HEAD: usize = 48;
const FRAME_HEAD: usize = 68;
/// Where the packets below keep their bytes: the kernel leaves a gap behind the head.
const DATA: usize = 82;
/// The marks of a packet with a tag of a told kind, and of one with a time of the card.
const TAGGED: u32 = 0x51;
const OF_CARD: u32 = 1 << 31;

/// Places in a block: its number of packets, its first one, and in a packet its next one, its nanoseconds, the bytes kept
/// and where they begin.
const PACKETS: usize = 12;
const FIRST: usize = 16;
const NEXT: usize = 0;
const NANOS: usize = 8;
const KEPT: usize = 12;
const BEGIN: usize = 24;

/// Writes `value` at `at`.
fn set(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes.get_mut(at..at + value.len()).expect("room").copy_from_slice(value);
}

/// A packet at 7.000000005 s from card 3, with `data` of `length` bytes.
fn packet(data: &[u8], length: u32, marks: u32) -> Vec<u8> {
    let mut packet = vec![0; (DATA + data.len()).next_multiple_of(8)];
    let next = u32::try_from(packet.len()).expect("short");
    let kept = u32::try_from(data.len()).expect("short");
    for (at, word) in [
        (NEXT, next),
        (4, 7),
        (NANOS, 5),
        (KEPT, kept),
        (16, length),
        (20, marks),
        (32, 0x6007),
        (52, 3),
    ] {
        set(&mut packet, at, &word.to_ne_bytes());
    }
    set(&mut packet, BEGIN, &82_u16.to_ne_bytes());
    set(&mut packet, 36, &0x88a8_u16.to_ne_bytes());
    set(&mut packet, 50, &[8, 0]);
    set(&mut packet, DATA, data);
    packet
}

/// A block of `packets`, as the kernel closes it: the last one has no next.
fn block(packets: &[Vec<u8>]) -> Vec<u8> {
    let mut block = vec![0; BLOCK_HEAD];
    set(&mut block, PACKETS, &u32::try_from(packets.len()).expect("few").to_ne_bytes());
    set(&mut block, FIRST, &48_u32.to_ne_bytes());
    let mut last = BLOCK_HEAD;
    for packet in packets {
        last = block.len();
        block.extend(packet);
    }
    if !packets.is_empty() {
        set(&mut block, last + NEXT, &[0; 4]);
    }
    block
}

/// A block of two packets, the second at the place that is given beside it.
fn two() -> (Vec<u8>, usize) {
    let first = packet(b"first", 5, 1);
    let second = BLOCK_HEAD + first.len();
    (block(&[first, packet(b"second", 900, TAGGED | OF_CARD)]), second)
}

#[test]
fn the_packets_of_a_block_come_in_their_order() {
    let (block, _) = two();
    let read: Result<Vec<_>, _> = Frames::new(&block).expect("a block").collect();
    let first = Frame {
        at: Nanos::new(7_000_000_005),
        is_card_time: false,
        length: Bytes::new(5),
        data: b"first",
        tag: None,
        card: 3,
        protocol: [8, 0],
    };
    let tag = Some(VlanTag([0x88, 0xa8, 0x60, 7]));
    let second = Frame {
        is_card_time: true,
        length: Bytes::new(900),
        data: b"second",
        tag,
        ..first
    };
    assert_eq!(read, Ok(vec![first, second]));
    assert_eq!(check(&block), Ok(2));
}

#[test]
fn a_block_without_packets_has_none() {
    assert_eq!(check(&block(&[])), Ok(0));
}

#[test]
fn a_block_that_is_cut_is_refused() {
    let (block, second) = two();
    for len in 0..block.len() {
        let cut = check(block.get(..len).expect("shorter"));
        // behind the last byte of a packet stands a gap that nobody needs
        let is_whole = len >= second + DATA + b"second".len();
        assert_eq!(cut.is_ok(), is_whole, "{len} bytes: {cut:?}");
    }
    assert_eq!(check(block.get(..BLOCK_HEAD - 1).expect("shorter")), Err(Broken::Block));
}

#[test]
fn a_length_or_an_offset_that_lies_is_refused() {
    let (whole, second) = two();
    let head = u32::try_from(FRAME_HEAD).expect("short");
    let words = [
        // the first packet begins in the block's head, or outside the block
        (FIRST, 0, Broken::Frame),
        (FIRST, 47, Broken::Frame),
        (FIRST, u32::MAX, Broken::Frame),
        // the next one begins in this one's head, nowhere, or outside
        (BLOCK_HEAD + NEXT, 0, Broken::Frame),
        (BLOCK_HEAD + NEXT, 1, Broken::Frame),
        (BLOCK_HEAD + NEXT, head - 1, Broken::Frame),
        (BLOCK_HEAD + NEXT, u32::MAX, Broken::Frame),
        // the last one has a next, though the block ends
        (second + NEXT, u32::MAX, Broken::Frame),
        // there are more packets than the block has, or fewer than a next says
        (PACKETS, 3, Broken::Frame),
        (PACKETS, u32::MAX, Broken::Frame),
        // the bytes reach into the next packet, or outside
        (BLOCK_HEAD + KEPT, 7, Broken::Data),
        (BLOCK_HEAD + KEPT, u32::MAX, Broken::Data),
        (second + KEPT, u32::MAX, Broken::Data),
        // a part of a second that is a whole one
        (BLOCK_HEAD + NANOS, 1_000_000_000, Broken::Time),
        (second + NANOS, u32::MAX, Broken::Time),
    ];
    for (at, value, why) in words {
        let mut block = whole.clone();
        set(&mut block, at, &value.to_ne_bytes());
        assert_eq!(check(&block), Err(why), "{value} at {at}");
    }
    // the bytes begin in the packet's own head, or outside it
    for begin in [0, 67, u16::MAX] {
        let mut block = whole.clone();
        set(&mut block, second + BEGIN, &begin.to_ne_bytes());
        assert_eq!(check(&block), Err(Broken::Data), "bytes from {begin}");
    }
}

#[test]
fn any_word_of_a_block_may_be_anything() {
    let (whole, _) = two();
    let values = [
        0,
        1,
        2,
        47,
        48,
        67,
        68,
        88,
        0xffff,
        0x7fff_ffff,
        0x8000_0000,
        u32::MAX - 1,
        u32::MAX,
    ];
    for at in (0..whole.len() - 4).step_by(2) {
        for value in values {
            let mut block = whole.clone();
            set(&mut block, at, &value.to_ne_bytes());
            // `check` panics where a packet has bytes that are not its own
            check(&block).ok();
        }
    }
}

#[test]
fn packets_before_a_broken_one_are_given() {
    let (mut block, second) = two();
    set(&mut block, second + KEPT, &u32::MAX.to_ne_bytes());
    let read: Vec<_> = Frames::new(&block).expect("a block").collect();
    assert_eq!(read.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false]);
}

//! Any bytes as a capture, for the fuzz target `pcap`, the replay of its corpus and the other tests.

use sw_pcap::{BLOCK_MAX, COMMENT_MAX, INTERFACES_MAX, LinkType, PcapError, Reader, Step};

/// A packet read, on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub link: LinkType,
    pub interface: u32,
    pub time: Option<i64>,
    pub length: u32,
    pub data: Vec<u8>,
}

/// Reads `file`, fed in pieces of two sizes, to its end or to the first error.
///
/// # Panics
///
/// When a packet is of no interface told, longer than a block may be, or something is read after the end: what the
/// fuzzer looks for. Also when the size of the pieces changes what is read.
pub fn read(file: &[u8]) -> (Vec<Read>, Option<PcapError>) {
    let whole = fed(file, usize::MAX);
    assert_eq!(fed(file, 1 + file.len() % 23), whole, "read in pieces");
    whole
}

/// Reads `file`, fed `piece` bytes at a time.
fn fed(file: &[u8], piece: usize) -> (Vec<Read>, Option<PcapError>) {
    let (mut packets, mut left) = (Vec::new(), file);
    let mut reader = Reader::default();
    let error = loop {
        match reader.step() {
            Ok(Step::Packet(packet)) => {
                assert!(packet.data.len() <= BLOCK_MAX, "a packet of {} bytes", packet.data.len());
                let comment = packet.comment.map_or(0, |comment| comment.kept.len());
                assert!(comment <= COMMENT_MAX, "a comment of {comment} bytes");
                packets.push(Read {
                    link: packet.link,
                    interface: packet.interface,
                    time: packet.time.map(|time| time.get()),
                    length: packet.length.get(),
                    data: packet.data.to_vec(),
                });
            }
            Ok(Step::Hungry) if left.is_empty() => reader.end(),
            Ok(Step::Hungry) => {
                let (next, rest) = left.split_at(piece.min(left.len()));
                reader.feed(next);
                left = rest;
            }
            Ok(Step::End) => break None,
            Err(error) => break Some(error),
        }
    };
    assert!(matches!(reader.step(), Ok(Step::End)), "nothing follows the end");
    assert!(reader.position().get() <= file.len() as u64, "it read past the file");
    let interfaces = reader.interfaces();
    assert!(interfaces.len() <= INTERFACES_MAX, "{} interfaces", interfaces.len());
    for packet in &packets {
        let of = interfaces.get(packet.interface as usize).expect("an interface told");
        assert_eq!(of.link, packet.link, "the link type of its interface");
    }
    (packets, error)
}

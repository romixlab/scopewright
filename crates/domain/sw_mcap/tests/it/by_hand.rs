//! A file made by hand from the specification, byte by byte, so that the writer and the reader are not wrong together.

use crate::fuzzed::{Read, read};

/// 15 November 2025, 09:46:40 UTC, in nanoseconds.
const FIRST_AT: u64 = 1_763_200_000_000_000_000;
/// The same in the order of the file, and one and two seconds later.
const AT: [u8; 8] = [0x00, 0x00, 0xf8, 0xe3, 0x0e, 0x25, 0x78, 0x18];
const AT_1S: [u8; 8] = [0x00, 0xca, 0x92, 0x1f, 0x0f, 0x25, 0x78, 0x18];
const AT_2S: [u8; 8] = [0x00, 0x94, 0x2d, 0x5b, 0x0f, 0x25, 0x78, 0x18];

/// The CRC-32 of the records in the chunk, as another program than this one counted it.
const CHUNK_CRC: [u8; 4] = [0xf5, 0x89, 0x0c, 0x4b];

/// Two topics: `/bench` in JSON, and `/p` in protobuf with the double `x`. A message stands alone, two are in a chunk.
fn file() -> Vec<u8> {
    let parts: [&[u8]; 52] = [
        // the magic
        b"\x89MCAP0\r\n",
        // Header: 15 bytes, no profile, the library
        &[0x01, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[7, 0, 0, 0],
        b"by hand",
        // Schema 1: 31 bytes, its name, its encoding, its data
        &[0x03, 31, 0, 0, 0, 0, 0, 0, 0, 1, 0],
        &[5, 0, 0, 0],
        b"Bench",
        &[10, 0, 0, 0],
        b"jsonschema",
        &[2, 0, 0, 0],
        b"{}",
        // Channel 1 of schema 1: its topic, its encoding, no metadata
        &[0x04, 26, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0],
        &[6, 0, 0, 0],
        b"/bench",
        &[4, 0, 0, 0],
        b"json",
        &[0, 0, 0, 0],
        // Schema 2: `message P { optional double x = 1; }` in the package t, as a FileDescriptorSet
        &[0x03, 46, 0, 0, 0, 0, 0, 0, 0, 2, 0],
        &[3, 0, 0, 0],
        b"t.P",
        &[8, 0, 0, 0],
        b"protobuf",
        &[21, 0, 0, 0],
        &[0x0a, 19, 0x12, 1, b't', 0x22, 14, 0x0a, 1, b'P'],
        &[0x12, 9, 0x0a, 1, b'x', 0x18, 1, 0x20, 1, 0x28, 1],
        // Channel 2 of schema 2, with the unit of x
        &[0x04, 41, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0],
        &[2, 0, 0, 0],
        b"/p",
        &[8, 0, 0, 0],
        b"protobuf",
        &[15, 0, 0, 0, 6, 0, 0, 0],
        b"unit.x",
        &[1, 0, 0, 0],
        b"V",
        // Message 0 of channel 1
        &[0x05, 41, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
        &AT,
        &AT,
        b"{\"v\":1.5,\"on\":true}",
        // Chunk: 129 bytes, from when to when, 89 bytes of records with their checksum, not compressed
        &[0x06, 129, 0, 0, 0, 0, 0, 0, 0],
        &AT_1S,
        &AT_2S,
        &[89, 0, 0, 0, 0, 0, 0, 0],
        &CHUNK_CRC,
        &[0, 0, 0, 0, 89, 0, 0, 0, 0, 0, 0, 0],
        // in it the later message first
        &[0x05, 40, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0],
        &AT_2S,
        &AT_2S,
        b"{\"v\":2,\"on\":false}",
        &[0x05, 31, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0],
        &AT_1S,
        &AT_1S,
        // field 1, a double: 2.5
        &[0x09, 0, 0, 0, 0, 0, 0, 0x04, 0x40],
    ];
    [parts.concat(), end()].concat()
}

/// The index of the chunk's messages, and the end of the file: it has no summary.
fn end() -> Vec<u8> {
    let parts: [&[u8]; 11] = [
        // Message Index of channel 1 and of channel 2: when each message was logged, and where it begins in the chunk
        &[0x07, 22, 0, 0, 0, 0, 0, 0, 0, 1, 0, 16, 0, 0, 0],
        &AT_2S,
        &[0; 8],
        &[0x07, 22, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0, 0, 0],
        &AT_1S,
        &[49, 0, 0, 0, 0, 0, 0, 0],
        // Data End without a checksum
        &[0x0f, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        // Footer: no summary, no offsets, no checksum
        &[0x02, 20, 0, 0, 0, 0, 0, 0, 0],
        &[0; 16],
        &[0; 4],
        b"\x89MCAP0\r\n",
    ];
    parts.concat()
}

fn message(topic: &str, at: u64, data: &[u8], values: u64) -> Read {
    Read {
        topic: topic.to_owned(),
        at: FIRST_AT + at,
        data: data.to_vec(),
        values: Some(values),
    }
}

#[test]
fn a_file_made_by_hand_reads() {
    let (messages, faults) = read(&file());
    let expected = [
        message("/bench", 0, b"{\"v\":1.5,\"on\":true}", 2),
        // a chunk is given in the order of its times
        message("/p", 1_000_000_000, &[0x09, 0, 0, 0, 0, 0, 0, 0x04, 0x40], 1),
        message("/bench", 2_000_000_000, b"{\"v\":2,\"on\":false}", 2),
    ];
    assert_eq!(messages, expected);
    assert_eq!(faults, []);
}

#[test]
fn the_corpus_has_the_file_made_by_hand() {
    assert_eq!(file(), include_bytes!("../../../../../fuzz/corpus/mcap/by_hand"));
}

/// Wherever it is cut, the whole messages before the cut are read, and the cut is told.
#[test]
fn a_cut_file_reads_as_far_as_it_goes() {
    let whole = file();
    let all = read(&whole).0;
    let end = whole.len() - end().len();
    for cut in 8..end {
        let (messages, faults) = read(whole.get(..cut).expect("a part"));
        assert!(messages.iter().all(|message| all.contains(message)), "cut at {cut}: {messages:?}");
        assert!(!faults.is_empty(), "cut at {cut}: it is not told");
    }
    let (messages, _) = read(whole.get(..end - 1).expect("a part"));
    assert_eq!(messages.len(), 2, "the last message in the chunk alone is cut");
}

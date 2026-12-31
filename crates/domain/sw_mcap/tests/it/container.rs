//! The container alone, written and read back.

#![expect(clippy::indexing_slicing, reason = "a test indexes what it built; a wrong index is a failed test")]

use crate::fuzzed::read;
use std::collections::BTreeMap;
use sw_mcap::container::{ChannelText, MAGIC, McapError, SchemaText, Writer};
use ww_si::Nanos;

/// The messages of the test files: more than one chunk holds.
const MESSAGES: u64 = 40_000;

/// A file of [MESSAGES] messages in two channels, each with its number.
fn file() -> Vec<u8> {
    let mut file = Vec::new();
    let mut writer = Writer::new(&mut file, "test").expect("a head");
    let schema = SchemaText { name: "N", encoding: "jsonschema", data: b"{}" };
    let schema = writer.schema(schema).expect("a schema");
    let told = BTreeMap::from([("unit.n".to_owned(), "V".to_owned())]);
    let channels = ["a", "b"].map(|topic| {
        let channel = ChannelText { schema, topic, encoding: "json", metadata: &told };
        writer.channel(channel).expect("a channel")
    });
    for number in 0..MESSAGES {
        let channel = if number % 2 == 0 { channels[0] } else { channels[1] };
        writer.message(channel, Nanos::new(number), number.to_string().as_bytes()).expect("a message");
    }
    writer.metadata("notes", &told).expect("metadata");
    writer.finish().expect("an end");
    file
}

fn number(bytes: &[u8]) -> usize {
    usize::try_from(u64::from_le_bytes(bytes.try_into().expect("eight bytes"))).expect("a place in the file")
}

/// The records of `bytes`: the kind and the content of each.
fn records(mut bytes: &[u8]) -> Vec<(u8, &[u8])> {
    let mut records = Vec::new();
    while let [kind, rest @ ..] = bytes {
        let (length, rest) = rest.split_at(8);
        let (content, rest) = rest.split_at(number(length));
        records.push((*kind, content));
        bytes = rest;
    }
    records
}

#[test]
fn what_is_written_reads_back_in_chunks() {
    let file = file();
    let (messages, faults) = read(&file);
    assert_eq!(faults, []);
    let numbers: Vec<_> = messages.iter().map(|message| (message.at, message.topic.as_str(), message.data.clone())).collect();
    let expected: Vec<_> = (0..MESSAGES).map(|n| (n, if n % 2 == 0 { "a" } else { "b" }, n.to_string().into_bytes())).collect();
    assert_eq!(numbers, expected);
}

/// The head of a chunk is read here by the specification alone: two times, the size of its records and their checksum, then
/// the name of the compression behind its length.
#[test]
fn every_chunk_is_smaller_than_its_records() {
    let file = file();
    let records = records(&file[MAGIC.len()..file.len() - MAGIC.len()]);
    let chunks: Vec<_> = records.iter().filter(|record| record.0 == 0x06).map(|record| record.1).collect();
    assert!(chunks.len() > 1, "{} chunks", chunks.len());
    for chunk in chunks {
        assert_eq!(&chunk[28..35], b"\x03\0\0\0lz4");
        assert!(chunk.len() < number(&chunk[16..24]), "{} bytes", chunk.len());
    }
}

/// The summary is walked here by the specification alone, without the reader.
#[test]
fn the_summary_leads_to_the_chunks_and_has_its_checksum() {
    let file = file();
    assert!(file.starts_with(&MAGIC));
    assert!(file.ends_with(&MAGIC));
    // the footer: its kind, its length, where the summary and the offsets begin, the checksum; then the magic
    let footer = file.len() - MAGIC.len() - 29;
    assert_eq!(file[footer], 0x02);
    let summary = number(&file[footer + 9..footer + 17]);
    let offsets = number(&file[footer + 17..footer + 25]);
    let crc = u32::from_le_bytes(file[footer + 25..footer + 29].try_into().expect("four bytes"));
    assert_eq!(crc, crc32fast::hash(&file[summary..footer + 25]));
    let kinds: Vec<_> = records(&file[summary..offsets]).iter().map(|record| record.0).collect();
    let chunks = kinds.iter().filter(|kind| **kind == 0x08).count();
    assert!(chunks > 1, "{kinds:?}");
    let expected = [vec![0x03, 0x04, 0x04, 0x0b], vec![0x08; chunks], vec![0x0d]].concat();
    assert_eq!(kinds, expected, "schemas, channels, statistics, chunks, metadata");
    for (kind, content) in records(&file[offsets..footer]) {
        assert_eq!(kind, 0x0e);
        let (start, length) = (number(&content[1..9]), number(&content[9..17]));
        assert!(
            records(&file[start..start + length]).iter().all(|record| record.0 == content[0]),
            "a group of one kind"
        );
    }
    let mut messages = 0;
    for (kind, content) in records(&file[summary..offsets]) {
        match kind {
            0x08 => {
                let (at, length) = (number(&content[16..24]), number(&content[24..32]));
                assert_eq!(file[at], 0x06, "a chunk begins where its index says");
                assert_eq!(number(&file[at + 1..at + 9]) + 9, length);
                messages += records_of(&file, content);
            }
            0x0b => assert_eq!(number(&content[..8]), 40_000),
            _ => {}
        }
    }
    assert_eq!(messages, 40_000, "each message is in an index");
}

/// How many messages the message indexes have that the chunk index `content` names.
fn records_of(file: &[u8], content: &[u8]) -> usize {
    let length = u32::from_le_bytes(content[32..36].try_into().expect("four bytes")) as usize;
    let offsets = &content[36..36 + length];
    let mut messages = 0;
    for entry in offsets.chunks(10) {
        let at = number(&entry[2..10]);
        assert_eq!(file[at], 0x07, "a message index begins where the chunk index says");
        assert_eq!(file[at + 9..at + 11], entry[..2], "and is of its channel");
        // the entries are of 16 bytes, behind the channel and the length of the list
        messages += (number(&file[at + 1..at + 9]) - 6) / 16;
    }
    messages
}

#[test]
fn what_is_no_mcap_file_or_lies_about_itself_is_told() {
    assert_eq!(read(b"RIFF....WAVE").1, [McapError::NotMcap]);
    assert_eq!(read(b"").1, [McapError::NotMcap]);
    // a record of no kind
    let (_, faults) = read(&[MAGIC.as_slice(), &[0; 9]].concat());
    assert!(matches!(faults.as_slice(), [McapError::Damaged { .. }]), "{faults:?}");
    // a schema of more bytes than there are
    let (_, faults) = read(&[MAGIC.as_slice(), &[0x03], &[0xff; 8], &[0; 40]].concat());
    assert!(matches!(faults.as_slice(), [McapError::Cut { .. }]), "{faults:?}");
}

/// Each byte of a file with a compressed chunk is changed in turn.
#[test]
fn damage_in_a_file_never_ends_the_reading_of_it_with_a_panic() {
    let whole = include_bytes!("../../../../../fuzz/corpus/mcap/lz4");
    for place in 8..whole.len() {
        let mut file = whole.to_vec();
        file[place] ^= 0xff;
        read(&file);
    }
}

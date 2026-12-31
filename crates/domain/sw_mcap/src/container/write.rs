//! A file written front to back: chunks with their index, then the summary.

use super::{MAGIC, compress, op, put};
use crc32fast::Hasher;
use std::collections::BTreeMap;
use std::io::{self, Write};
use ww_si::{Bytes, Nanos};

/// Bytes of messages after which a chunk is closed.
const CHUNK_BYTES: usize = 1 << 20;

/// A schema to write.
#[derive(Debug, Clone, Copy)]
pub struct SchemaText<'a> {
    /// The name of the message type.
    pub name: &'a str,
    /// What `data` is: `protobuf`.
    pub encoding: &'a str,
    /// The definition of the type.
    pub data: &'a [u8],
}

/// A channel to write.
#[derive(Debug, Clone, Copy)]
pub struct ChannelText<'a> {
    /// The number of its schema.
    pub schema: u16,
    /// What its messages are about.
    pub topic: &'a str,
    /// How its messages are written: `protobuf`.
    pub encoding: &'a str,
    /// What else is known of it.
    pub metadata: &'a BTreeMap<String, String>,
}

/// The chunk that is being filled.
#[derive(Debug, Default)]
struct Filling {
    records: Vec<u8>,
    /// Of each channel, when its messages were logged and where they begin.
    places: BTreeMap<u16, Vec<(u64, u64)>>,
    span: Option<(u64, u64)>,
}

/// A chunk that is written, as the summary tells it.
#[derive(Debug)]
struct ChunkIndex {
    span: (u64, u64),
    at: u64,
    length: u64,
    /// Where the index of each channel stands.
    indexes: Vec<(u16, u64)>,
    indexes_length: u64,
    compression: &'static str,
    packed: u64,
    size: Bytes<u64>,
}

/// Writes a file into `W`.
#[derive(Debug)]
pub struct Writer<W> {
    out: W,
    /// Bytes written so far.
    at: u64,
    crc: Hasher,
    filling: Filling,
    /// The records of the schemas and of the channels, which the summary repeats.
    schemas: Vec<Vec<u8>>,
    channels: Vec<Vec<u8>>,
    chunks: Vec<ChunkIndex>,
    /// Where each metadata record stands, its length and its name.
    metadata: Vec<(u64, u64, String)>,
    /// The messages of each channel.
    counts: BTreeMap<u16, u64>,
    span: Option<(u64, u64)>,
}

/// `span` with `at` in it.
fn wider(span: Option<(u64, u64)>, at: u64) -> Option<(u64, u64)> {
    Some(span.map_or((at, at), |(first, last)| (first.min(at), last.max(at))))
}

impl<W: Write> Writer<W> {
    /// A file in `out` that `library` writes.
    pub fn new(out: W, library: &str) -> io::Result<Self> {
        let mut writer = Self {
            out,
            at: 0,
            crc: Hasher::new(),
            filling: Filling::default(),
            schemas: Vec::new(),
            channels: Vec::new(),
            chunks: Vec::new(),
            metadata: Vec::new(),
            counts: BTreeMap::new(),
            span: None,
        };
        let mut head = MAGIC.to_vec();
        put::record(&mut head, op::HEADER, |out| {
            put::text(out, "");
            put::text(out, library);
        });
        writer.write(&head)?;
        Ok(writer)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.crc.update(bytes);
        self.at += bytes.len() as u64;
        Ok(())
    }

    /// The number of what comes after `before` others: 0 means none in the format.
    fn number(before: usize) -> io::Result<u16> {
        let number = u16::try_from(before + 1);
        number.map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
    }

    /// Adds a schema and gives its number.
    pub fn schema(&mut self, schema: SchemaText<'_>) -> io::Result<u16> {
        let number = Self::number(self.schemas.len())?;
        let mut record = Vec::new();
        put::record(&mut record, op::SCHEMA, |out| {
            put::u16(out, number);
            put::text(out, schema.name);
            put::text(out, schema.encoding);
            put::bytes(out, schema.data);
        });
        self.write(&record)?;
        self.schemas.push(record);
        Ok(number)
    }

    /// Adds a channel and gives its number.
    pub fn channel(&mut self, channel: ChannelText<'_>) -> io::Result<u16> {
        let number = Self::number(self.channels.len())?;
        let mut record = Vec::new();
        put::record(&mut record, op::CHANNEL, |out| {
            put::u16(out, number);
            put::u16(out, channel.schema);
            put::text(out, channel.topic);
            put::text(out, channel.encoding);
            put::texts(out, channel.metadata);
        });
        self.write(&record)?;
        self.channels.push(record);
        Ok(number)
    }

    /// Adds a message of `channel` that was logged at `at`.
    pub fn message(&mut self, channel: u16, at: Nanos<u64>, data: &[u8]) -> io::Result<()> {
        let at = at.get();
        let count = self.counts.entry(channel).or_default();
        // the format counts in 32 bits and lets the number wrap
        let sequence = *count as u32;
        *count += 1;
        let place = self.filling.records.len() as u64;
        self.filling.places.entry(channel).or_default().push((at, place));
        self.filling.span = wider(self.filling.span, at);
        self.span = wider(self.span, at);
        put::record(&mut self.filling.records, op::MESSAGE, |out| {
            put::u16(out, channel);
            put::u32(out, sequence);
            put::u64(out, at);
            put::u64(out, at);
            out.extend(data);
        });
        if self.filling.records.len() >= CHUNK_BYTES {
            self.close_chunk()
        } else {
            Ok(())
        }
    }

    /// Writes the chunk that is being filled, and the index of its messages.
    fn close_chunk(&mut self) -> io::Result<()> {
        let Filling { records, places, span } = core::mem::take(&mut self.filling);
        let Some(span) = span else { return Ok(()) };
        let (size, crc) = (Bytes::new(records.len() as u64), crc32fast::hash(&records));
        let (compression, packed) = compress::packed(records)?;
        let at = self.at;
        let mut out = Vec::with_capacity(packed.len() + 64);
        put::record(&mut out, op::CHUNK, |out| {
            put::u64(out, span.0);
            put::u64(out, span.1);
            put::u64(out, size.get());
            put::u32(out, crc);
            put::text(out, compression);
            put::u64(out, packed.len() as u64);
            out.extend(&packed);
        });
        let length = out.len() as u64;
        let mut indexes = Vec::new();
        for (channel, mut places) in places {
            places.sort_unstable();
            indexes.push((channel, at + out.len() as u64));
            put::record(&mut out, op::MESSAGE_INDEX, |out| {
                put::u16(out, channel);
                put::each(out, places, |out, (time, place)| {
                    put::u64(out, time);
                    put::u64(out, place);
                });
            });
        }
        let indexes_length = out.len() as u64 - length;
        self.write(&out)?;
        let packed = packed.len() as u64;
        self.chunks.push(ChunkIndex {
            span,
            at,
            length,
            indexes,
            indexes_length,
            compression,
            packed,
            size,
        });
        Ok(())
    }

    /// Adds the metadata record `name`.
    pub fn metadata(&mut self, name: &str, entries: &BTreeMap<String, String>) -> io::Result<()> {
        // it stands behind the messages that came before
        self.close_chunk()?;
        let mut record = Vec::new();
        put::record(&mut record, op::METADATA, |out| {
            put::text(out, name);
            put::texts(out, entries);
        });
        self.metadata.push((self.at, record.len() as u64, name.to_owned()));
        self.write(&record)
    }

    /// Writes the last chunk, the summary and the end mark. Nothing can be added after it.
    pub fn finish(&mut self) -> io::Result<()> {
        self.close_chunk()?;
        let crc = core::mem::take(&mut self.crc).finalize();
        let mut end = Vec::new();
        put::record(&mut end, op::DATA_END, |out| put::u32(out, crc));
        self.write(&end)?;
        let summary_at = self.at;
        let mut out = Vec::new();
        let mut groups = Vec::new();
        for (kind, records) in self.summary() {
            if !records.is_empty() {
                groups.push((kind, summary_at + out.len() as u64, records.len() as u64));
                out.extend(records);
            }
        }
        let offsets_at = summary_at + out.len() as u64;
        for (kind, at, length) in groups {
            put::record(&mut out, op::SUMMARY_OFFSET, |out| {
                out.push(kind);
                put::u64(out, at);
                put::u64(out, length);
            });
        }
        // the checksum covers the footer up to itself
        let mut footer = vec![op::FOOTER];
        put::u64(&mut footer, 20);
        put::u64(&mut footer, summary_at);
        put::u64(&mut footer, offsets_at);
        out.extend(footer);
        let crc = crc32fast::hash(&out);
        put::u32(&mut out, crc);
        out.extend(MAGIC);
        self.write(&out)?;
        self.out.flush()
    }

    /// The groups of records of the summary, by their kind.
    fn summary(&self) -> [(u8, Vec<u8>); 5] {
        let (mut statistics, mut chunks, mut metadata) = (Vec::new(), Vec::new(), Vec::new());
        put::record(&mut statistics, op::STATISTICS, |out| self.statistics(out));
        for chunk in &self.chunks {
            put::record(&mut chunks, op::CHUNK_INDEX, |out| chunk.put(out));
        }
        for (at, length, name) in &self.metadata {
            put::record(&mut metadata, op::METADATA_INDEX, |out| {
                put::u64(out, *at);
                put::u64(out, *length);
                put::text(out, name);
            });
        }
        [
            (op::SCHEMA, self.schemas.concat()),
            (op::CHANNEL, self.channels.concat()),
            (op::STATISTICS, statistics),
            (op::CHUNK_INDEX, chunks),
            (op::METADATA_INDEX, metadata),
        ]
    }

    fn statistics(&self, out: &mut Vec<u8>) {
        let (first, last) = self.span.unwrap_or_default();
        put::u64(out, self.counts.values().sum());
        // each has a number of 16 bits
        put::u16(out, self.schemas.len() as u16);
        put::u32(out, self.channels.len() as u32);
        // no attachments
        put::u32(out, 0);
        put::u32(out, self.metadata.len() as u32);
        put::u32(out, self.chunks.len() as u32);
        put::u64(out, first);
        put::u64(out, last);
        put::each(out, &self.counts, |out, (channel, count)| {
            put::u16(out, *channel);
            put::u64(out, *count);
        });
    }
}

impl ChunkIndex {
    fn put(&self, out: &mut Vec<u8>) {
        put::u64(out, self.span.0);
        put::u64(out, self.span.1);
        put::u64(out, self.at);
        put::u64(out, self.length);
        put::each(out, &self.indexes, |out, (channel, at)| {
            put::u16(out, *channel);
            put::u64(out, *at);
        });
        put::u64(out, self.indexes_length);
        put::text(out, self.compression);
        put::u64(out, self.packed);
        put::u64(out, self.size.get());
    }
}

//! A file read front to back, fed the bytes it [lacks](Reader::lacks).
//!
//! It does not follow the index: a file whose writer was stopped has none, and every message is wanted anyway.

use super::take::{Take, head};
use super::{
    CHANNELS_MAX, CHUNK_BYTES_MAX, FAULTS_MAX, HEAD_BYTES, MAGIC, MESSAGE_HEAD_BYTES, McapError, RECORD_BYTES_MAX, SCHEMAS_BYTES_MAX,
    compress, op,
};
use core::ops::Range;
use std::collections::BTreeMap;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Bytes read of a record of which only the name is told.
const NAMED_BYTES: u64 = 4_096;

/// The definition of a message type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    /// The name of the type.
    pub name: String,
    /// What `data` is: `protobuf`, `jsonschema`, `ros2msg`.
    pub encoding: String,
    /// The definition.
    pub data: Vec<u8>,
}

/// A stream of messages of one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    /// The number of its schema, 0 for none.
    pub schema: u16,
    /// What its messages are about.
    pub topic: String,
    /// How its messages are written: `protobuf`, `json`, `cdr`.
    pub encoding: String,
    /// What else the file says of it.
    pub metadata: BTreeMap<String, String>,
}

/// A message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message<'b> {
    /// The number of its channel.
    pub channel: u16,
    /// When it was logged.
    pub at: Nanos<u64>,
    /// Its bytes.
    pub data: &'b [u8],
}

/// The messages of a chunk, or one that stands alone, in the order of their times.
#[derive(Debug, Default)]
pub struct Batch {
    bytes: Vec<u8>,
    places: Vec<(Nanos<u64>, u16, Range<usize>)>,
}

impl Batch {
    /// The messages.
    pub fn messages(&self) -> impl Iterator<Item = Message<'_>> {
        self.places.iter().map(|(at, channel, place)| Message {
            channel: *channel,
            at: *at,
            data: self.bytes.get(place.clone()).unwrap_or_default(),
        })
    }
}

/// The record that is read next.
#[derive(Debug, Clone, Copy)]
struct Body {
    kind: u8,
    /// Where the record begins.
    at: Bytes<u64>,
    /// Where its content ends.
    end: Bytes<u64>,
    /// How much of its content is read.
    wanted: Bytes<u64>,
}

/// What is read next.
#[derive(Debug, Clone, Copy)]
enum Step {
    Magic,
    Head,
    Body(Body),
    Over,
}

/// Reads a file.
#[derive(Debug)]
pub struct Reader {
    size: Bytes<u64>,
    at: Bytes<u64>,
    step: Step,
    schemas: BTreeMap<u16, Schema>,
    schemas_bytes: usize,
    channels: BTreeMap<u16, Channel>,
    faults: Vec<McapError>,
    more_faults: Count<Item, u64>,
    doubtful: Count<Item, u64>,
    attachments: Vec<String>,
    more_attachments: Count<Item, u64>,
    metadata: Count<Item, u64>,
}

/// Counts one more.
fn count(items: &mut Count<Item, u64>) {
    *items = Count::new(items.get().saturating_add(1));
}

impl Reader {
    /// A reader of a file of `size`.
    #[must_use]
    pub fn new(size: Bytes<u64>) -> Self {
        let none = Count::new(0);
        let mut reader = Self {
            size,
            at: Bytes::new(0),
            step: Step::Magic,
            schemas: BTreeMap::new(),
            schemas_bytes: 0,
            channels: BTreeMap::new(),
            faults: Vec::new(),
            more_faults: none,
            doubtful: none,
            attachments: Vec::new(),
            more_attachments: none,
            metadata: none,
        };
        if size.get() < MAGIC.len() as u64 {
            reader.stop(McapError::NotMcap);
        }
        reader
    }

    /// Where in the file the bytes lie that [feed](Self::feed) takes next; none at the end. They are within the file and at
    /// most [RECORD_BYTES_MAX].
    #[must_use]
    pub fn lacks(&self) -> Option<Range<u64>> {
        let start = self.at.get();
        let length = match self.step {
            Step::Magic => MAGIC.len() as u64,
            Step::Head => HEAD_BYTES as u64,
            Step::Body(body) => body.wanted.get(),
            Step::Over => return None,
        };
        Some(start..start.saturating_add(length))
    }

    /// Takes the bytes it lacked and gives the messages in them.
    pub fn feed(&mut self, bytes: Vec<u8>) -> Batch {
        match self.step {
            Step::Magic if bytes == MAGIC => {
                self.go_to(Bytes::new(MAGIC.len() as u64));
                Batch::default()
            }
            Step::Magic => {
                self.stop(McapError::NotMcap);
                Batch::default()
            }
            Step::Head => {
                self.head(&bytes);
                Batch::default()
            }
            Step::Body(body) => {
                self.go_to(body.end);
                self.body(body, bytes)
            }
            Step::Over => Batch::default(),
        }
    }

    /// How much of the file is read, of how much.
    #[must_use]
    pub fn read(&self) -> (Bytes<u64>, Bytes<u64>) {
        (self.at, self.size)
    }

    /// The schemas read so far, by their number.
    #[must_use]
    pub fn schemas(&self) -> &BTreeMap<u16, Schema> {
        &self.schemas
    }

    /// The channels read so far, by their number.
    #[must_use]
    pub fn channels(&self) -> &BTreeMap<u16, Channel> {
        &self.channels
    }

    /// What was wrong with the file, the first [FAULTS_MAX] of it.
    #[must_use]
    pub fn faults(&self) -> &[McapError] {
        &self.faults
    }

    /// How many faults there are beyond those told one by one.
    #[must_use]
    pub fn more_faults(&self) -> Count<Item, u64> {
        self.more_faults
    }

    /// Chunks whose checksum or size is wrong. Their messages are read.
    #[must_use]
    pub fn doubtful_chunks(&self) -> Count<Item, u64> {
        self.doubtful
    }

    /// The names of the files that are attached, the first [FAULTS_MAX], and how many more there are. They are not read.
    #[must_use]
    pub fn attachments(&self) -> (&[String], Count<Item, u64>) {
        (&self.attachments, self.more_attachments)
    }

    /// How many metadata records there are, without those the export of this crate writes. They are not read.
    #[must_use]
    pub fn metadata(&self) -> Count<Item, u64> {
        self.metadata
    }

    fn fault(&mut self, fault: McapError) {
        if self.faults.len() < FAULTS_MAX {
            self.faults.push(fault);
        } else {
            count(&mut self.more_faults);
        }
    }

    fn stop(&mut self, fault: McapError) {
        self.step = Step::Over;
        self.fault(fault);
    }

    /// Goes on with the record at `at`.
    fn go_to(&mut self, at: Bytes<u64>) {
        self.at = at;
        if self.size.get().saturating_sub(at.get()) < HEAD_BYTES as u64 {
            // a chunk that is cut is told already
            if matches!(self.faults.last(), Some(McapError::Cut { .. })) {
                self.step = Step::Over;
            } else {
                self.stop(McapError::Cut { at });
            }
        } else {
            self.step = Step::Head;
        }
    }

    /// Takes the head of the record that begins here.
    fn head(&mut self, bytes: &[u8]) {
        let at = self.at;
        let Some((kind, length)) = head(bytes) else {
            return self.stop(McapError::Cut { at });
        };
        match kind {
            0 => return self.stop(McapError::Damaged { at, why: "it is of no kind" }),
            op::DATA_END | op::FOOTER => {
                self.step = Step::Over;
                return;
            }
            _ => {}
        }
        let start = at.get() + HEAD_BYTES as u64;
        let room = self.size.get() - start;
        let is_named = matches!(kind, op::ATTACHMENT | op::METADATA);
        let is_read = is_named || matches!(kind, op::SCHEMA | op::CHANNEL | op::MESSAGE | op::CHUNK);
        if length > room {
            // the chunk a writer was stopped in has whole messages
            if kind != op::CHUNK || room > RECORD_BYTES_MAX.get() {
                return self.stop(McapError::Cut { at });
            }
            self.fault(McapError::Cut { at });
        }
        let length = length.min(room);
        let end = Bytes::new(start + length);
        if !is_read {
            return self.go_to(end);
        }
        let wanted = if is_named { length.min(NAMED_BYTES) } else { length };
        if wanted > RECORD_BYTES_MAX.get() {
            self.fault(McapError::TooLong { at });
            return self.go_to(end);
        }
        self.at = Bytes::new(start);
        self.step = Step::Body(Body { kind, at, end, wanted: Bytes::new(wanted) });
    }

    /// Takes the content of a record.
    fn body(&mut self, body: Body, bytes: Vec<u8>) -> Batch {
        let mut batch = Batch::default();
        match body.kind {
            op::CHUNK => match self.chunk(body.at, &bytes) {
                Ok(chunk) => return chunk,
                Err(fault) => self.fault(fault),
            },
            op::ATTACHMENT => self.attachment(&bytes),
            op::METADATA => {
                let is_own = Take(&bytes).text().is_some_and(|name| name.starts_with(crate::export::OWN));
                if !is_own {
                    count(&mut self.metadata);
                }
            }
            kind => {
                self.record((kind, body.at), (&bytes, 0), &mut batch);
                batch.bytes = bytes;
            }
        }
        batch
    }

    /// Notes the name of an attached file.
    fn attachment(&mut self, bytes: &[u8]) {
        let mut content = Take(bytes);
        // when it was logged and made
        let times = content.u64().and(content.u64());
        let name = times.and_then(|_| content.text()).unwrap_or("?");
        if self.attachments.len() < FAULTS_MAX {
            self.attachments.push(name.to_owned());
        } else {
            count(&mut self.more_attachments);
        }
    }

    /// Takes a record that may stand in a chunk or alone: `bytes` begin at `from` of the batch.
    fn record(&mut self, (kind, at): (u8, Bytes<u64>), (bytes, from): (&[u8], usize), batch: &mut Batch) {
        let is_read = match kind {
            op::SCHEMA => self.schema(bytes),
            op::CHANNEL => self.channel(bytes),
            op::MESSAGE => message(bytes, from).map(|place| batch.places.push(place)),
            _ => Some(()),
        };
        if is_read.is_none() {
            self.fault(McapError::Damaged { at, why: "its content does not read" });
        }
    }

    fn schema(&mut self, bytes: &[u8]) -> Option<()> {
        let mut content = Take(bytes);
        let number = content.u16().filter(|number| *number != 0)?;
        let schema = Schema {
            name: content.text()?.to_owned(),
            encoding: content.text()?.to_owned(),
            data: content.short()?.to_vec(),
        };
        if self.schemas.contains_key(&number) {
            return Some(());
        }
        self.schemas_bytes = self.schemas_bytes.saturating_add(bytes.len());
        if self.schemas.len() < CHANNELS_MAX && self.schemas_bytes <= SCHEMAS_BYTES_MAX {
            self.schemas.insert(number, schema);
        } else {
            self.too_many();
        }
        Some(())
    }

    fn channel(&mut self, bytes: &[u8]) -> Option<()> {
        let mut content = Take(bytes);
        let number = content.u16()?;
        let channel = Channel {
            schema: content.u16()?,
            topic: content.text()?.to_owned(),
            encoding: content.text()?.to_owned(),
            metadata: content.texts()?.into_iter().collect(),
        };
        if self.channels.contains_key(&number) {
            return Some(());
        }
        if self.channels.len() < CHANNELS_MAX {
            self.channels.insert(number, channel);
        } else {
            self.too_many();
        }
        Some(())
    }

    fn too_many(&mut self) {
        if !self.faults.contains(&McapError::TooMany) {
            self.fault(McapError::TooMany);
        }
    }

    /// The messages of the chunk at `at`, in the order of their times.
    fn chunk(&mut self, at: Bytes<u64>, bytes: &[u8]) -> Result<Batch, McapError> {
        let damaged = McapError::Damaged { at, why: "the head of the chunk does not read" };
        let (size, crc, compression, packed) = chunk_head(bytes).ok_or(damaged)?;
        if size > CHUNK_BYTES_MAX.get() {
            return Err(McapError::TooLong { at });
        }
        let (records, fault) = compress::opened(at, (compression, packed))?;
        let is_cut = matches!(self.faults.last(), Some(McapError::Cut { .. }));
        let is_wrong = records.len() as u64 != size || (crc != 0 && crc32fast::hash(&records) != crc);
        if let Some(fault) = fault {
            self.fault(fault);
        } else if is_wrong && !is_cut {
            count(&mut self.doubtful);
        }
        let mut batch = Batch::default();
        let mut from = 0;
        while let Some((kind, length)) = records.get(from..).and_then(head) {
            let start = from + HEAD_BYTES;
            let end = usize::try_from(length).ok().and_then(|length| start.checked_add(length));
            let Some((end, content)) = end.and_then(|end| Some((end, records.get(start..end)?))) else {
                break;
            };
            self.record((kind, at), (content, start), &mut batch);
            from = end;
        }
        if from < records.len() {
            self.fault(McapError::Damaged { at, why: "the last record in the chunk is cut" });
        }
        batch.places.sort_by_key(|(at, _, _)| *at);
        batch.bytes = records;
        Ok(batch)
    }
}

/// The size, the checksum, the compression and the records of a chunk. The records of one that is cut are as many as there
/// are.
fn chunk_head(bytes: &[u8]) -> Option<(u64, u32, &str, &[u8])> {
    let mut content = Take(bytes);
    // when its first and last messages were logged
    content.u64()?;
    content.u64()?;
    let (size, crc, compression, length) = (content.u64()?, content.u32()?, content.text()?, content.u64()?);
    let length = usize::try_from(length).unwrap_or(usize::MAX).min(content.0.len());
    Some((size, crc, compression, content.0.get(..length)?))
}

/// Where the message is whose content `bytes` begin at `from`.
fn message(bytes: &[u8], from: usize) -> Option<(Nanos<u64>, u16, Range<usize>)> {
    let mut content = Take(bytes);
    let channel = content.u16()?;
    // its number in its channel
    content.u32()?;
    let at = Nanos::new(content.u64()?);
    // when it was sent
    content.u64()?;
    Some((at, channel, from + MESSAGE_HEAD_BYTES..from + bytes.len()))
}

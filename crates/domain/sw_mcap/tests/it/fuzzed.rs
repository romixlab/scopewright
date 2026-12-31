//! Any bytes as an MCAP file, for the fuzz target `mcap`, the replay of its corpus and the other tests.

use sw_mcap::container::{McapError, RECORD_BYTES_MAX, Reader};
use ww_si::Bytes;

/// A message read, on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub topic: String,
    pub at: u64,
    pub data: Vec<u8>,
    /// How many values it has, where it reads by its schema.
    pub values: Option<u64>,
}

/// Reads `file` to its end, each message by the schema of its channel, and says what was wrong with it.
///
/// # Panics
///
/// When the reader asks for bytes past the file or stands still: what the fuzzer looks for.
pub fn read(file: &[u8]) -> (Vec<Read>, Vec<McapError>) {
    let mut reader = Reader::new(Bytes::new(file.len() as u64));
    let mut messages = Vec::new();
    let mut steps = 0;
    while let Some(part) = reader.lacks() {
        assert!(part.end - part.start <= RECORD_BYTES_MAX.get(), "it wants {part:?} at once");
        // a record takes nine bytes at least, and two steps at most
        steps += 1;
        assert!(steps <= file.len(), "it stands still at {part:?}");
        let bytes = file.get(part.start as usize..part.end as usize).expect("bytes of the file");
        let batch = reader.feed(bytes.to_vec());
        for message in batch.messages() {
            let channel = reader.channels().get(&message.channel);
            let schema = channel.and_then(|channel| reader.schemas().get(&channel.schema));
            let values = channel
                .zip(schema)
                .and_then(|(channel, schema)| sw_mcap::values_of(schema, &channel.encoding, message.data));
            messages.push(Read {
                topic: channel.map_or_else(String::new, |channel| channel.topic.clone()),
                at: message.at.get(),
                data: message.data.to_vec(),
                values: values.map(|values| values.get()),
            });
        }
    }
    (messages, reader.faults().to_vec())
}

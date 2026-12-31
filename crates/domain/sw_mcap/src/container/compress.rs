//! The records of a chunk, compressed and not.

use super::{CHUNK_BYTES_MAX, McapError};
use lz4_flex::frame::{FrameDecoder, FrameEncoder};
use ruzstd::decoding::StreamingDecoder;
use std::io::{self, Read, Write as _};
use ww_si::Bytes;

/// The name of the compression that is written.
const LZ4: &str = "lz4";
const ZSTD: &str = "zstd";

/// `records` compressed and the name of how, or as they are where that is not shorter.
pub(super) fn packed(records: Vec<u8>) -> io::Result<(&'static str, Vec<u8>)> {
    let mut encoder = FrameEncoder::new(Vec::new());
    encoder.write_all(&records)?;
    let packed = encoder.finish().map_err(io::Error::other)?;
    Ok(if packed.len() < records.len() {
        (LZ4, packed)
    } else {
        ("", records)
    })
}

/// The records of the chunk at `at`, compressed by `name` into `packed`, as far as they decompress, and what was wrong.
///
/// # Errors
///
/// None of it reads.
pub(super) fn opened(at: Bytes<u64>, (name, packed): (&str, &[u8])) -> Result<(Vec<u8>, Option<McapError>), McapError> {
    let failed = |why: String| McapError::Compressed { at, why };
    match name {
        "" => Ok((packed.to_vec(), None)),
        LZ4 => unpacked(at, FrameDecoder::new(packed)),
        ZSTD => unpacked(at, StreamingDecoder::new(packed).map_err(|error| failed(error.to_string()))?),
        _ => Err(McapError::UnknownCompression { at, name: name.chars().take(32).collect() }),
    }
}

/// What `decoder` gives, at most as much as a chunk may have.
fn unpacked(at: Bytes<u64>, decoder: impl Read) -> Result<(Vec<u8>, Option<McapError>), McapError> {
    let mut records = Vec::new();
    let read = decoder.take(CHUNK_BYTES_MAX.get() + 1).read_to_end(&mut records);
    if records.len() as u64 > CHUNK_BYTES_MAX.get() {
        return Err(McapError::TooLong { at });
    }
    // what came before the error stays in the buffer
    let fault = read.err().map(|error| McapError::Compressed { at, why: error.to_string() });
    Ok((records, fault))
}

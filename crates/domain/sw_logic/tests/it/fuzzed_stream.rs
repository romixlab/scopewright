//! Any bytes as the chunks of a stream, for the fuzz target `logic_stream` and the replay of its corpus.

use sw_logic::stream::StreamLevels;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_logic_analyzer::{Encoding, Fixed, RawLayout, StreamChunkOwned};
use ww_si::Count;

/// The most stretches read of one chunk: a quiet one may last for hours.
const STRETCHES_MAX: usize = 64;

/// Reads `data` as a stream: its first bytes say the channels with the encoding and the width of a word. Each chunk comes
/// after a byte with its length; a length of 0 says that as many chunks were lost as the next byte tells. Returns the
/// levels read.
///
/// # Panics
///
/// When the stream gives other than whole samples, or a sample twice.
pub fn read(data: &[u8]) -> usize {
    let [shape, width, rest @ ..] = data else { return 0 };
    let channels = usize::from(shape & 0x1F) + 1;
    let encoding = if shape & 0x80 == 0 { Encoding::Raw } else { Encoding::Transitions };
    let layout = RawLayout { width: Fixed::new(*width) };
    let Ok(mut stream) = StreamLevels::new(encoding, layout, channels) else {
        return 0;
    };
    let (mut rest, mut levels, mut next, mut all) = (rest, Vec::new(), 0, 0);
    while let Some((len, after)) = rest.split_first() {
        if *len == 0 {
            let Some((lost, after)) = after.split_first() else { break };
            stream.lost(Count::new(u64::from(*lost)));
            rest = after;
            continue;
        }
        let Some((chunk, after)) = after.split_at_checked(usize::from(*len)) else {
            break;
        };
        rest = after;
        let Ok(chunk) = StreamChunkOwned::from_ww_bytes_owned(chunk) else {
            continue;
        };
        if stream.take(&chunk).is_err() {
            break;
        }
        for _ in 0..STRETCHES_MAX {
            let Some(first) = stream.levels(&mut levels) else { break };
            assert_eq!(levels.len() % channels, 0, "whole samples alone");
            assert!(first.get() >= next, "each sample once, in order");
            next = first.get() + (levels.len() / channels) as u64;
            all += levels.len();
        }
    }
    all
}

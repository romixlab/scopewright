//! Raw words of a capture as levels.

use crate::ChunkFault;
use ww_logic_analyzer::{RawChunkOwned, RawLayout, SampleRange};
use ww_si::{Bytes, Index};

/// The bits of a word that `layout` says, once a word has a bit for each of so many `channels`.
///
/// # Errors
///
/// [ChunkFault::Width].
pub fn width_of(layout: RawLayout, channels: usize) -> Result<u32, ChunkFault> {
    let width = layout.width.get();
    if matches!(width, 1 | 2 | 4 | 8 | 16 | 32) && usize::from(width) >= channels {
        Ok(u32::from(width))
    } else {
        Err(ChunkFault::Width { width: layout.width, channels })
    }
}

/// Puts the levels of `chunk`, the answer to `asked`, into `levels`: all `channels` of one sample before those of the next.
/// A word has `width` bits, as [width_of] gave. Returns the sample after its last.
///
/// # Errors
///
/// [ChunkFault] when the chunk does not answer what was asked; `levels` is not changed then.
pub fn levels(
    chunk: &RawChunkOwned,
    asked: SampleRange,
    (width, channels): (u32, usize),
    levels: &mut Vec<bool>,
) -> Result<Index<ww_si::units::Sample, u32>, ChunkFault> {
    if chunk.first != asked.first {
        return Err(ChunkFault::Begins { asked: asked.first, got: chunk.first });
    }
    let samples = chunk.samples.get();
    let to = Index::new(chunk.first.get().saturating_add(samples));
    if samples == 0 {
        return Err(ChunkFault::Empty);
    }
    if samples > asked.count.get() {
        return Err(ChunkFault::Past { to });
    }
    let needed = (u64::from(samples) * u64::from(width)).div_ceil(8);
    let got = chunk.data.len() as u64;
    if got < needed {
        return Err(ChunkFault::Short { needed: Bytes::new(needed), got: Bytes::new(got) });
    }
    levels.reserve((samples as usize).saturating_mul(channels));
    for sample in 0..samples as usize {
        let word = word(&chunk.data, sample, width as usize);
        levels.extend((0..channels).map(|channel| (word >> channel) & 1 == 1));
    }
    Ok(to)
}

/// Word number `at` of `data`: words shorter than a byte from its lowest bits on, longer ones with the low byte first.
fn word(data: &[u8], at: usize, width: usize) -> u32 {
    let byte = |at: usize| u32::from(data.get(at).copied().unwrap_or(0));
    if width < 8 {
        let bit = at * width;
        return (byte(bit / 8) >> (bit % 8)) & ((1 << width) - 1);
    }
    let bytes = width / 8;
    (0..bytes).fold(0, |word, nth| word | (byte(at * bytes + nth) << (8 * nth)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Fixed};

    fn chunk(first: u32, samples: u32, data: &[u8]) -> RawChunkOwned {
        RawChunkOwned {
            first: Index::new(first),
            samples: Count::new(samples),
            data: MaxLen::new(data.to_vec()).expect("short"),
        }
    }

    fn range(first: u32, count: u32) -> SampleRange {
        SampleRange { first: Index::new(first), count: Count::new(count) }
    }

    /// The levels as a digit for each channel, the first channel first.
    fn told(chunk: &RawChunkOwned, asked: SampleRange, shape: (u32, usize)) -> Result<Vec<String>, ChunkFault> {
        let mut all = Vec::new();
        levels(chunk, asked, shape, &mut all)?;
        let digits = |sample: &[bool]| sample.iter().map(|high| if *high { '1' } else { '0' }).collect();
        Ok(all.chunks(shape.1).map(digits).collect())
    }

    #[test]
    fn words_of_every_width_give_a_level_for_each_channel() {
        let all = range(0, 100);
        assert_eq!(told(&chunk(0, 3, &[0b101]), all, (1, 1)).unwrap(), ["1", "0", "1"]);
        assert_eq!(told(&chunk(0, 5, &[0b1110_0100, 0b01]), all, (2, 2)).unwrap(), ["00", "10", "01", "11", "10"]);
        assert_eq!(told(&chunk(0, 2, &[0x31]), all, (4, 3)).unwrap(), ["100", "110"]);
        assert_eq!(told(&chunk(0, 2, &[1, 0x80]), all, (8, 8)).unwrap(), ["10000000", "00000001"]);
        assert_eq!(told(&chunk(0, 1, &[2, 1]), all, (16, 9)).unwrap(), ["010000001"]);
        let wide = told(&chunk(0, 1, &[1, 0, 0, 0x80]), all, (32, 32)).unwrap();
        assert_eq!(wide, [format!("1{}1", "0".repeat(30))]);
    }

    #[test]
    fn a_chunk_that_does_not_answer_is_refused() {
        let asked = range(8, 8);
        let of = |chunk: &RawChunkOwned| told(chunk, asked, (8, 2)).expect_err("a fault");
        assert_eq!(of(&chunk(9, 1, &[0])), ChunkFault::Begins { asked: Index::new(8), got: Index::new(9) });
        assert_eq!(of(&chunk(8, 0, &[])), ChunkFault::Empty);
        assert_eq!(of(&chunk(8, 9, &[0; 9])), ChunkFault::Past { to: Index::new(17) });
        assert_eq!(of(&chunk(8, 3, &[0; 2])), ChunkFault::Short { needed: Bytes::new(3), got: Bytes::new(2) });
        assert!(width_of(RawLayout { width: Fixed::new(3) }, 2).is_err(), "no width of a word");
        assert!(width_of(RawLayout { width: Fixed::new(8) }, 9).is_err(), "a channel without a bit");
        assert_eq!(width_of(RawLayout { width: Fixed::new(16) }, 9), Ok(16));
    }
}

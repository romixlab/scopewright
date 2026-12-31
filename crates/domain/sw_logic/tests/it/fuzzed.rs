//! Any bytes as the chunks of a capture, for the fuzz target `logic_chunks` and the replay of its corpus.

use sw_logic::{Toggles, raw};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_logic_analyzer::{Fixed, RawChunkOwned, RawLayout, SampleRange, TransitionsChunkOwned};
use ww_si::{Count, Index};

/// The most samples a fuzzed capture has.
const SAMPLES_MAX: u32 = 1 << 14;

/// Reads `data` as a capture: its first bytes say the channels, the width of a word, the samples and which of the two
/// encodings follows, each chunk after a byte with its length. Returns the levels read.
///
/// # Panics
///
/// When a chunk gives other than whole samples, or more of them than there are.
pub fn read(data: &[u8]) -> usize {
    let [shape, width, low, high, rest @ ..] = data else { return 0 };
    let channels = usize::from(shape & 0x1F) + 1;
    let samples = u32::from(u16::from_le_bytes([*low, *high])) % SAMPLES_MAX + 1;
    let levels = if shape & 0x80 == 0 {
        raw_words(rest, (*width, channels), samples)
    } else {
        transitions(rest, channels, samples)
    };
    assert_eq!(levels.len() % channels, 0, "whole samples alone");
    assert!(levels.len() / channels <= samples as usize, "no sample past the last");
    levels.len()
}

/// The chunks of `data`, each after its length.
fn chunks(mut data: &[u8]) -> impl Iterator<Item = &[u8]> {
    core::iter::from_fn(move || {
        let (len, rest) = data.split_first()?;
        let (chunk, rest) = rest.split_at_checked(usize::from(*len))?;
        data = rest;
        Some(chunk)
    })
}

fn raw_words(data: &[u8], (width, channels): (u8, usize), samples: u32) -> Vec<bool> {
    let mut levels = Vec::new();
    let Ok(width) = raw::width_of(RawLayout { width: Fixed::new(width) }, channels) else {
        return levels;
    };
    let mut next = 0;
    for chunk in chunks(data).filter_map(|chunk| RawChunkOwned::from_ww_bytes_owned(chunk).ok()) {
        let asked = SampleRange { first: Index::new(next), count: Count::new(samples - next) };
        match raw::levels(&chunk, asked, (width, channels), &mut levels) {
            Ok(to) => next = to.get(),
            Err(_) => break,
        }
    }
    levels
}

fn transitions(data: &[u8], channels: usize, samples: u32) -> Vec<bool> {
    let mut levels = Vec::new();
    let mut toggles = Toggles::new(channels, Count::new(samples));
    for chunk in chunks(data).filter_map(|chunk| TransitionsChunkOwned::from_ww_bytes_owned(chunk).ok()) {
        if toggles.take(&chunk).is_err() {
            break;
        }
        while toggles.wanted().is_none() && levels.len() < channels * samples as usize {
            toggles.levels(&mut levels);
        }
    }
    levels
}

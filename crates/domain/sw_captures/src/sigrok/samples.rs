//! Samples in the unpacked bytes of a session file, whose chunks may end anywhere in a sample.

use crate::lane::Line;
use ww_si::units::Sample;
use ww_si::{Bytes, Count};

/// Cuts bytes that come in pieces into samples of the same length, and counts those of bytes that are lost.
#[derive(Debug, Clone)]
pub struct Samples {
    unit: usize,
    /// The first bytes of a sample whose others are still to come.
    held: Vec<u8>,
    /// The bytes still to come of a sample that lost its first ones.
    skipped: usize,
    /// The samples still to come.
    left: u64,
}

impl Samples {
    /// Cuts bytes into `samples` samples of `unit` bytes.
    pub fn new(unit: Bytes<u32>, samples: Count<Sample, u64>) -> Self {
        Self {
            unit: unit.get().max(1) as usize,
            held: Vec::new(),
            skipped: 0,
            left: samples.get(),
        }
    }

    /// Gives `each` every sample that is whole with these `bytes`.
    pub fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(&[u8])) {
        let (skipped, mut bytes) = bytes.split_at(self.skipped.min(bytes.len()));
        self.skipped -= skipped.len();
        if !self.held.is_empty() {
            let (first, rest) = bytes.split_at((self.unit - self.held.len()).min(bytes.len()));
            self.held.extend_from_slice(first);
            bytes = rest;
            if self.held.len() < self.unit {
                return;
            }
            let held = core::mem::take(&mut self.held);
            self.give(&held, &mut each);
        }
        let whole = bytes.chunks_exact(self.unit);
        self.held.extend_from_slice(whole.remainder());
        whole.for_each(|sample| self.give(sample, &mut each));
    }

    fn give(&mut self, sample: &[u8], each: &mut impl FnMut(&[u8])) {
        if let Some(left) = self.left.checked_sub(1) {
            self.left = left;
            each(sample);
        }
    }

    /// Says that the next `bytes` are lost, and gives the samples that are lost with them.
    pub fn lose(&mut self, bytes: Bytes<u64>) -> Count<Sample, u64> {
        let skipped = bytes.get().min(self.skipped as u64);
        self.skipped -= skipped as usize;
        let lost = (bytes.get() - skipped).saturating_add(self.held.len() as u64);
        if lost == 0 {
            return Count::new(0);
        }
        self.held.clear();
        let unit = self.unit as u64;
        // below a unit, which has a few bytes
        self.skipped += (lost.next_multiple_of(unit) - lost) as usize;
        let samples = lost.div_ceil(unit).min(self.left);
        self.left -= samples;
        Count::new(samples)
    }
}

/// Where the bit of each digital channel lies in a sample: its byte, and the bit in it.
#[derive(Debug, Clone)]
pub struct Bits(Vec<(usize, u8)>);

impl Bits {
    /// Those of `lines`: channel 0 has the lowest bit of the first byte.
    pub fn of(lines: &[Line]) -> Self {
        let bit = |line: &Line| (usize::from(line.number.get() / 8), 1 << (line.number.get() % 8));
        Self(lines.iter().map(bit).collect())
    }

    /// Adds the levels in `sample` to `levels`.
    pub fn spread(&self, sample: &[u8], levels: &mut Vec<bool>) {
        levels.extend(self.0.iter().map(|(byte, bit)| sample.get(*byte).is_some_and(|byte| byte & bit != 0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(unit: u32, count: u64) -> Samples {
        Samples::new(Bytes::new(unit), Count::new(count))
    }

    #[test]
    fn a_sample_may_lie_in_two_pieces() {
        let bytes: Vec<u8> = (0..12).collect();
        for size in 1..=12 {
            let mut cut = samples(4, 3);
            let mut given = Vec::new();
            bytes.chunks(size).for_each(|piece| cut.feed(piece, |sample| given.push(sample.to_vec())));
            assert_eq!(given, [[0, 1, 2, 3], [4, 5, 6, 7], [8, 9, 10, 11]], "pieces of {size}");
        }
    }

    #[test]
    fn the_samples_behind_a_loss_keep_their_places() {
        let mut cut = samples(4, 4);
        let mut given = Vec::new();
        cut.feed(&[0, 1, 2, 3, 4], |sample| given.push(sample.to_vec()));
        // the second sample lost its end, and the third its first byte
        assert_eq!(cut.lose(Bytes::new(4)).get(), 2);
        cut.feed(&[9, 10, 11, 12, 13, 14, 15], |sample| given.push(sample.to_vec()));
        assert_eq!(given, [[0, 1, 2, 3], [12, 13, 14, 15]]);
        assert_eq!(cut.lose(Bytes::new(400)).get(), 0, "never more than there are");
    }

    #[test]
    fn a_channel_has_its_bit_from_the_lowest_of_the_first_byte_on() {
        let line = |number| Line { number: ww_si::Index::new(number), name: String::new() };
        let mut levels = Vec::new();
        Bits::of(&[line(0), line(7), line(9)]).spread(&[0b1000_0000, 0b10], &mut levels);
        assert_eq!(levels, [false, true, true]);
    }
}

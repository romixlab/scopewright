//! Short sound clips written as WAV files, for the tests of the code that opens and plays sound files (FILE-2).
//!
//! A test makes the clip it reads, so no recording is ever committed.

use std::io;
use std::path::Path;

/// A mono integer PCM clip: its rate and the width of a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    /// Samples a second.
    pub rate: u32,
    /// Bytes a sample: 1 to 8.
    pub bytes: u16,
}

impl Clip {
    /// Writes `samples` as a WAV file at `path`, each cut to the clip's width, little-endian.
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// The clip is wider than 8 bytes, or its data is over 4 GiB.
    pub fn wav(self, path: &Path, samples: &[i64]) -> io::Result<()> {
        let width = usize::from(self.bytes);
        assert!((1..=8).contains(&width), "a sample is 1 to 8 bytes, not {width}");
        let data = u32::try_from(samples.len() * width).expect("a test clip is far below 4 GiB");
        let mut out = Vec::with_capacity(44 + samples.len() * width);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        // PCM, one channel
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&self.rate.to_le_bytes());
        out.extend_from_slice(&(self.rate * u32::from(self.bytes)).to_le_bytes());
        out.extend_from_slice(&self.bytes.to_le_bytes());
        out.extend_from_slice(&(self.bytes * 8).to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        for s in samples {
            out.extend_from_slice(s.to_le_bytes().get(..width).expect("the width is at most 8 bytes"));
        }
        std::fs::write(path, out)
    }
}

/// `samples` of a sawtooth over the full scale of `bits`, a step of a large prime so neighbours differ.
#[must_use]
pub fn saw(bits: u32, samples: u32) -> Vec<i64> {
    let span = 1i64 << bits;
    (0..i64::from(samples)).map(|k| (k * 7919 % span) - span / 2).collect()
}

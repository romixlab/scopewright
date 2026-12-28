//! Samples taken block by block from a sound file or a stored track, and converted to a wider type without losing a
//! bit (FILE-10): a track widened for a file placed onto it keeps every sample of its runs.

use crate::SoundError;
use sw_sound_files::{SampleValue, SoundFile};

/// Full scale of a 16-bit sample: 2^15.
const FULL_16: f32 = 32_768.0;
/// Full scale of a 32-bit sample: 2^31.
const FULL_32: f64 = 2_147_483_648.0;

/// A sample a track stores, which a series writer takes.
pub(crate) trait Value: ww_tape::Sample + Copy + Default + Send + Sync + 'static {}

impl<T: ww_tape::Sample + Copy + Default + Send + Sync + 'static> Value for T {}

/// A stored sample that converts to `U` exactly, full scale staying full scale: a 16-bit integer to a 32-bit one or a
/// float, a 32-bit integer or float to a 64-bit float.
pub(crate) trait Widen<U>: Copy {
    /// The sample as `U`.
    fn to_wide(self) -> U;
}

impl Widen<i16> for i16 {
    fn to_wide(self) -> i16 {
        self
    }
}

impl Widen<i32> for i16 {
    fn to_wide(self) -> i32 {
        i32::from(self) << 16
    }
}

impl Widen<f32> for i16 {
    fn to_wide(self) -> f32 {
        f32::from(self) / FULL_16
    }
}

impl Widen<f64> for i16 {
    fn to_wide(self) -> f64 {
        f64::from(self) / f64::from(FULL_16)
    }
}

impl Widen<i32> for i32 {
    fn to_wide(self) -> i32 {
        self
    }
}

impl Widen<f64> for i32 {
    fn to_wide(self) -> f64 {
        f64::from(self) / FULL_32
    }
}

impl Widen<f32> for f32 {
    fn to_wide(self) -> f32 {
        self
    }
}

impl Widen<f64> for f32 {
    fn to_wide(self) -> f64 {
        f64::from(self)
    }
}

/// Where a write takes its samples from, block by block, as `T`: a sound file, or the stored track of a run.
pub(crate) trait Blocks<T> {
    /// Replaces `out` with the next block, the channels of each sample interleaved: the index of its first sample, or
    /// `None` past the last block. A block may be empty: there is more.
    fn next_block(&mut self, out: &mut Vec<T>) -> Result<Option<u64>, SoundError>;
}

impl<T: SampleValue> Blocks<T> for SoundFile {
    fn next_block(&mut self, out: &mut Vec<T>) -> Result<Option<u64>, SoundError> {
        Ok(Self::next_block(self, out)?.map(|first| first.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::Widen;

    #[test]
    fn a_widened_sample_keeps_its_value_at_full_scale() {
        let wide: i32 = (-12_345_i16).to_wide();
        assert_eq!(wide, -12_345 * 65_536, "16 to 32-bit shifts by 16");
        let float: f32 = i16::MIN.to_wide();
        assert!((float - -1.0).abs() < f32::EPSILON, "full scale stays 1");
        let double: f64 = i32::MIN.to_wide();
        assert!((double - -1.0).abs() < f64::EPSILON, "full scale stays 1");
        let exact: f64 = 0x0123_4567_i32.to_wide();
        assert_eq!((exact * 2_147_483_648.0).to_bits(), f64::from(0x0123_4567_i32).to_bits(), "every bit kept");
    }
}

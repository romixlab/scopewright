//! The types samples are read as.

use symphonia_core::audio::GenericAudioBufferRef;

/// A type [SoundFile::next_block](crate::SoundFile::next_block) reads samples as: `i16` and `i32` at full scale, `f32`
/// from -1 to 1.
///
/// A wider encoding read as a narrower type keeps its high bits: 24-bit read as `i16` drops the low 8. Read
/// [Encoding::Int8](crate::Encoding::Int8) and [Encoding::Int16](crate::Encoding::Int16) as `i16`, the other integers as
/// `i32` and floats as `f32` to keep every bit but those of a 64-bit float.
pub trait SampleValue: Copy + Default + Send + Sync + 'static + sealed::Sealed {}

impl SampleValue for i16 {}
impl SampleValue for i32 {}
impl SampleValue for f32 {}

pub(crate) mod sealed {
    use super::GenericAudioBufferRef;

    /// What the readers of this crate make samples from.
    pub trait Sealed: Sized {
        /// The sample nearest to `value`, whose full scale is 1, at most full scale.
        fn of_float(value: f32) -> Self;

        /// The sample of `value`, whose full scale is 2^31; the low bits a narrower type lacks are dropped.
        fn of_int(value: i32) -> Self;

        /// Replaces `out` with the samples of `buffer`, the channels of each interleaved.
        fn of_buffer(buffer: &GenericAudioBufferRef<'_>, out: &mut Vec<Self>);
    }
}

impl sealed::Sealed for f32 {
    fn of_float(value: f32) -> Self {
        value
    }

    fn of_int(value: i32) -> Self {
        // exact for the 24 bits a float holds
        (f64::from(value) / 2_147_483_648.0) as Self
    }

    fn of_buffer(buffer: &GenericAudioBufferRef<'_>, out: &mut Vec<Self>) {
        buffer.copy_to_vec_interleaved(out);
    }
}

impl sealed::Sealed for i16 {
    fn of_float(value: f32) -> Self {
        // the cast keeps to full scale
        (value * 32_768.0).round() as Self
    }

    fn of_int(value: i32) -> Self {
        // 16 bits are left, so the cast drops none
        (value >> 16) as Self
    }

    fn of_buffer(buffer: &GenericAudioBufferRef<'_>, out: &mut Vec<Self>) {
        buffer.copy_to_vec_interleaved(out);
    }
}

impl sealed::Sealed for i32 {
    fn of_float(value: f32) -> Self {
        // the cast keeps to full scale
        (f64::from(value) * 2_147_483_648.0).round() as Self
    }

    fn of_int(value: i32) -> Self {
        value
    }

    fn of_buffer(buffer: &GenericAudioBufferRef<'_>, out: &mut Vec<Self>) {
        buffer.copy_to_vec_interleaved(out);
    }
}

#[cfg(test)]
mod tests {
    use super::sealed::Sealed as _;

    #[test]
    fn a_float_becomes_an_integer_of_the_same_scale() {
        assert_eq!((i16::of_float(-1.0), i16::of_float(1.0), i16::of_float(0.5)), (i16::MIN, i16::MAX, 16_384));
        assert_eq!((i32::of_float(-1.0), i32::of_float(0.5)), (i32::MIN, 1 << 30));
    }

    #[test]
    fn an_integer_keeps_its_scale_in_every_type() {
        assert_eq!((i16::of_int(-12_345 << 16), i32::of_int(-12_345 << 16)), (-12_345, -12_345 << 16));
        assert_eq!(f32::of_int(i32::MIN).to_bits(), (-1.0f32).to_bits());
    }
}

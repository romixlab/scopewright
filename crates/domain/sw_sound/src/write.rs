//! How a sound track of the session is laid out: its label, how it stores its samples, and where they stand.

use crate::SoundError;
use eventfull_sound::AudioInfo;
use eventfull_time::{Tick, TickSpan};
use sw_sound_files::Encoding;
use ww_si::units::Sample;
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::{Element, ElementDesc, TrackDefOwned};

/// The label of a sound file's track; its dimension [FILE] names the file.
pub const LABEL: &str = "Sound";

/// Whether `def` is a track of sound: a file's, or one of a sound card's take, whose label tells its channels (TL-296).
pub fn is_sound(def: &TrackDefOwned) -> bool {
    def.label == LABEL || eventfull_audio_record::is_samples(def)
}

/// The dimension of a sound file's track that names the file.
pub const FILE: &str = "file";
/// Most samples a file may hold, each with every channel: 2^32, over six hours at 192 kHz.
pub const SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 32);
/// Most values of silence pushed at once over a gap between two of a file's blocks.
pub(crate) const SILENCE_MAX: usize = 1 << 12;

/// How a sound track stores a sample: a 16 or 32-bit integer or a 32 or 64-bit float, the track's scale making each
/// full scale 1. Every run on one track stores the same: the store shows a run of another element as missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// 16-bit integers.
    I16,
    /// 32-bit integers.
    I32,
    /// 32-bit floats.
    F32,
    /// 64-bit floats: what holds both 32-bit integers and 32-bit floats (FILE-10).
    F64,
}

impl Stored {
    /// How a track stores the samples of a file that holds them as `encoding`: 8 and 16-bit integers as `i16`, 24
    /// and 32-bit as `i32`, floats as `f32`.
    pub const fn of(encoding: Encoding) -> Self {
        match encoding {
            Encoding::Int8 | Encoding::Int16 => Self::I16,
            Encoding::Int24 | Encoding::Int32 => Self::I32,
            Encoding::Float32 | Encoding::Float64 => Self::F32,
        }
    }

    /// The narrowest way to store that holds every sample stored as `self` or as `other` exactly (FILE-10): 16 and
    /// 32-bit integers as 32-bit integers, 16-bit integers and 32-bit floats as 32-bit floats, 32-bit integers and
    /// floats as 64-bit floats.
    pub const fn holding(self, other: Self) -> Self {
        match (self, other) {
            (Self::F64, _) | (_, Self::F64) | (Self::I32, Self::F32) | (Self::F32, Self::I32) => Self::F64,
            (Self::F32, _) | (_, Self::F32) => Self::F32,
            (Self::I32, _) | (_, Self::I32) => Self::I32,
            (Self::I16, Self::I16) => Self::I16,
        }
    }

    /// How a track of `element` stores a sample.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] for numbers of any other kind.
    pub(crate) fn of_element(element: &ElementDesc) -> Result<Self, SoundError> {
        [Self::I16, Self::I32, Self::F32, Self::F64]
            .into_iter()
            .find(|stored| ElementDesc::of(Element::of_scalar(stored.scalar())) == *element)
            .ok_or(SoundError::NotSound("its samples are neither 16 nor 32-bit integers nor 32 or 64-bit floats"))
    }

    /// The scalar of a stored sample.
    pub(crate) const fn scalar(self) -> Scalar {
        match self {
            Self::I16 => Scalar::I16,
            Self::I32 => Scalar::I32,
            Self::F32 => Scalar::F32,
            Self::F64 => Scalar::F64,
        }
    }

    /// Bytes a stored sample of one channel takes.
    pub(crate) const fn width(self) -> u64 {
        match self {
            Self::I16 => 2,
            Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// The element and scale of a track that stores so: the scale makes full scale 1.
    pub(crate) fn layout(self) -> (Element, Magnitude) {
        let scale = match self {
            Self::I16 => Magnitude::new(1, 1, 0, -15, 0),
            Self::I32 => Magnitude::new(1, 1, 0, -31, 0),
            Self::F32 | Self::F64 => Magnitude::ONE,
        };
        (Element::of_scalar(self.scalar()), scale)
    }
}

/// Where `samples` of sound of `info` stand from `start`: from the first to just after the last.
pub(crate) fn span_of(info: AudioInfo, start: Tick, samples: Count<Sample, u64>) -> Result<TickSpan, SoundError> {
    let end = i64::try_from(samples.get()).ok().and_then(|n| info.shape().tick_of(start, n));
    end.and_then(|end| TickSpan::new(start, end)).ok_or(SoundError::TooLong { max: SAMPLES_MAX })
}

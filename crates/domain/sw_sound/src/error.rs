//! Why a sound file could not be opened, or a track not read as sound.

use crate::SoundFileError;
use eventfull_store::StoreError;
use eventfull_symphonia::{ReshapeError, SymphoniaError};
use exact_units::Ratio64;
use sw_capture::CaptureError;
use ww_si::Count;
use ww_si::units::Sample;

/// A sound file could not be opened or written, or a track not read as sound.
#[derive(Debug)]
#[non_exhaustive]
pub enum SoundError {
    /// The file could not be opened or decoded.
    File(SoundFileError),
    /// The capture refused the track or its samples.
    Capture(CaptureError),
    /// The store refused a write or a read of the samples.
    Store(StoreError),
    /// The file holds more samples than [crate::SAMPLES_MAX].
    TooLong {
        /// The most samples a file may hold.
        max: Count<Sample, u64>,
    },
    /// The sound was asked at another rate or channels than its own.
    Shape,
    /// The span asked lies past the clock's ticks.
    Span,
    /// The track holds no sound: no series, a series of no numbers, or one of no samples.
    NotSound(&'static str),
    /// The spectrogram producer refused its settings, or failed to read the sound or write its result (TL-10).
    Spectrogram(eventfull_spectrogram::Error),
    /// The write was stopped before the file's end.
    Stopped,
    /// A run's sound could not be mixed or resampled to the shape asked (FILE-7).
    Reshape(Box<ReshapeError<SoundError>>),
    /// The spectrogram's worker threads could not be started (TL-10).
    Threads(eventfull_spectrogram::ThreadsError),
    /// The track is no series of numbers a spectrum reads (TL-307).
    Series(eventfull_follow::InputError),
    /// The runs under the span are sampled at different rates, or one real and the other complex: they share no bins.
    Rates {
        /// The first run's samples a second.
        one: Ratio64,
        /// Another run's.
        other: Ratio64,
    },
    /// The span holds too few samples in a row for a spectrum.
    Short {
        /// The fewest samples a spectrum reads.
        min: Count<Sample, u32>,
    },
}

impl core::fmt::Display for SoundError {
    // spirit-level: allow(function-complexity) one message per variant, a split would scatter them
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(e) => write!(f, "the sound file could not be read: {e}"),
            Self::Capture(_) => f.write_str("the capture refused the sound"),
            Self::Store(_) => f.write_str("the store refused the sound's samples"),
            Self::TooLong { max } => write!(f, "the sound file holds more than {} samples", max.get()),
            Self::Shape => f.write_str("the sound was asked at another rate or channels than its own"),
            Self::Span => f.write_str("the span asked lies past the clock's ticks"),
            Self::NotSound(why) => write!(f, "the track holds no sound: {why}"),
            Self::Spectrogram(e) => write!(f, "the spectrogram failed: {e}"),
            Self::Stopped => f.write_str("the sound file's read was stopped"),
            Self::Reshape(e) => write!(f, "the sound could not be reshaped: {e}"),
            Self::Threads(e) => write!(f, "the spectrogram's threads did not start: {e}"),
            Self::Series(e) => write!(f, "the track cannot be read: {e}"),
            Self::Rates { one, other } if one == other => {
                f.write_str("one run holds real samples, another complex ones: select one of them")
            }
            Self::Rates { one, other } => {
                write!(f, "the runs under the span have different sample rates, {one} and {other} Hz: select one of them")
            }
            Self::Short { min } => write!(f, "the span holds fewer than {} samples in a row", min.get()),
        }
    }
}

impl core::error::Error for SoundError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(e) => Some(e),
            Self::Capture(e) => Some(e),
            Self::Store(e) => Some(e),
            Self::Spectrogram(e) => Some(e),
            Self::Reshape(e) => Some(e),
            Self::Threads(e) => Some(e),
            Self::Series(e) => Some(e),
            Self::TooLong { .. }
            | Self::Short { .. }
            | Self::Rates { .. }
            | Self::Shape
            | Self::Span
            | Self::NotSound(_)
            | Self::Stopped => None,
        }
    }
}

impl From<SymphoniaError> for SoundError {
    fn from(e: SymphoniaError) -> Self {
        Self::File(e.into())
    }
}

impl From<sw_ogg::OggError> for SoundError {
    fn from(e: sw_ogg::OggError) -> Self {
        Self::File(e.into())
    }
}

impl From<CaptureError> for SoundError {
    fn from(e: CaptureError) -> Self {
        Self::Capture(e)
    }
}

impl From<StoreError> for SoundError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<eventfull_spectrogram::Error> for SoundError {
    fn from(e: eventfull_spectrogram::Error) -> Self {
        Self::Spectrogram(e)
    }
}

impl From<eventfull_spectrogram::ThreadsError> for SoundError {
    fn from(e: eventfull_spectrogram::ThreadsError) -> Self {
        Self::Threads(e)
    }
}

impl From<eventfull_follow::InputError> for SoundError {
    fn from(e: eventfull_follow::InputError) -> Self {
        Self::Series(e)
    }
}

impl From<ReshapeError<Self>> for SoundError {
    /// A read of the run's own sound fails as itself; a failed resampler is [Self::Reshape].
    fn from(e: ReshapeError<Self>) -> Self {
        match e {
            ReshapeError::Source(e) => e,
            other => Self::Reshape(Box::new(other)),
        }
    }
}

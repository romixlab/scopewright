//! Why a sound file does not open or read.

use crate::input::known;
use core::fmt;
use eventfull_symphonia::SymphoniaError;
use exact_units::Bytes;
use sw_ogg::OggError;

/// Why a sound file does not open or read.
#[derive(Debug)]
#[non_exhaustive]
pub enum SoundFileError {
    /// A WAV or FLAC file, or one of no known format.
    Symphonia(SymphoniaError),
    /// An Ogg file.
    Ogg(OggError),
    /// The source does not read or seek.
    Read(std::io::Error),
    /// A container that is read holds sound that is not.
    Codec {
        /// The container, as a person knows it.
        container: &'static str,
        /// What it holds.
        codec: String,
    },
    /// What a file must say of its sound is missing or contradicts itself.
    Header {
        /// The container, as a person knows it.
        container: &'static str,
        /// What is wrong.
        why: &'static str,
    },
    /// A table of a file is longer than is read.
    TooLong {
        /// The container, as a person knows it.
        container: &'static str,
        /// The longest table read.
        max: Bytes<u32>,
    },
    /// The decoder refuses what the file says of its sound.
    Decoder(symphonia_core::errors::Error),
}

impl SoundFileError {
    /// The error of a `container` whose header is wrong, and `why`.
    pub(crate) const fn header(container: &'static str, why: &'static str) -> Self {
        Self::Header { container, why }
    }

    /// The error of a `container` that holds `codec`.
    pub(crate) fn codec(container: &'static str, codec: impl Into<String>) -> Self {
        Self::Codec { container, codec: codec.into() }
    }

    /// The error of a `container` that holds the codec `code`, which `names` may name.
    pub(crate) fn unread(container: &'static str, code: [u8; 4], names: &[([u8; 4], &str)]) -> Self {
        let name = known(code, names).map_or_else(|| format!("the codec `{}`", code.escape_ascii()), str::to_owned);
        Self::codec(container, name)
    }
}

impl fmt::Display for SoundFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Symphonia(e) => e.fmt(f),
            Self::Ogg(e) => e.fmt(f),
            Self::Read(e) => write!(f, "the file does not read: {e}"),
            Self::Codec { container, codec } => write!(f, "the {container} file holds {codec}, which is not read"),
            Self::Header { container, why } => write!(f, "the header of the {container} file is damaged: {why}"),
            Self::TooLong { container, max } => {
                write!(f, "a table of the {container} file is longer than {} bytes, the most that is read", max.get())
            }
            Self::Decoder(e) => write!(f, "the sound does not decode: {e}"),
        }
    }
}

impl core::error::Error for SoundFileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Symphonia(e) => e.source(),
            Self::Ogg(e) => e.source(),
            Self::Read(e) => Some(e),
            Self::Decoder(e) => Some(e),
            Self::Codec { .. } | Self::Header { .. } | Self::TooLong { .. } => None,
        }
    }
}

impl From<SymphoniaError> for SoundFileError {
    fn from(e: SymphoniaError) -> Self {
        Self::Symphonia(e)
    }
}

impl From<OggError> for SoundFileError {
    fn from(e: OggError) -> Self {
        Self::Ogg(e)
    }
}

impl From<std::io::Error> for SoundFileError {
    fn from(e: std::io::Error) -> Self {
        Self::Read(e)
    }
}

impl From<symphonia_core::errors::Error> for SoundFileError {
    fn from(e: symphonia_core::errors::Error) -> Self {
        Self::Decoder(e)
    }
}

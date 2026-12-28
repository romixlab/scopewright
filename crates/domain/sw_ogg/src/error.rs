//! Why an Ogg file does not read as sound.

use core::fmt;
use exact_units::units::Channel;
use exact_units::{Bytes, Count};

/// Why an Ogg file does not read as sound.
#[derive(Debug)]
#[non_exhaustive]
pub enum OggError {
    /// The file could not be read or sought in.
    Read(std::io::Error),
    /// The source has not got these bytes yet: the same call goes on once it has.
    Wanted {
        /// Where they begin.
        at: Bytes<u64>,
        /// How many there are, those past the end of the file among them.
        len: Bytes<u32>,
    },
    /// The bytes hold no Ogg page.
    NotOgg,
    /// The file holds no Opus and no Vorbis, but this.
    Codec(&'static str),
    /// A header of the sound is missing or contradicts the format.
    Header(&'static str),
    /// The sound has more channels than are read.
    Channels(Count<Channel, u8>),
    /// The Opus decoder refuses the stream or a packet.
    Opus(opuscule::Error),
    /// The Vorbis decoder refuses the stream or a packet.
    Vorbis(symphonia_core::errors::Error),
    /// The headers are there, but no sample after them.
    Empty,
}

impl fmt::Display for OggError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => write!(f, "the file does not read: {e}"),
            Self::Wanted { at, len } => write!(f, "{} bytes of the file from byte {} on are not here yet", len.get(), at.get()),
            Self::NotOgg => f.write_str("the file is no Ogg file"),
            Self::Codec(name) => write!(f, "the Ogg file holds {name}; only Opus and Vorbis open"),
            Self::Header(why) => write!(f, "the header of the Ogg file is damaged: {why}"),
            Self::Channels(channels) => write!(f, "the Ogg file has {} channels, and at most 8 are read", channels.get()),
            Self::Opus(e) => write!(f, "the Opus sound does not decode: {e}"),
            Self::Vorbis(e) => write!(f, "the Vorbis sound does not decode: {e}"),
            Self::Empty => f.write_str("the Ogg file has no sound after its header"),
        }
    }
}

impl core::error::Error for OggError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Opus(e) => Some(e),
            Self::Vorbis(e) => Some(e),
            Self::Wanted { .. } | Self::NotOgg | Self::Codec(_) | Self::Header(_) | Self::Channels(_) | Self::Empty => None,
        }
    }
}

impl From<std::io::Error> for OggError {
    fn from(e: std::io::Error) -> Self {
        Self::Read(e)
    }
}

impl From<opuscule::Error> for OggError {
    fn from(e: opuscule::Error) -> Self {
        Self::Opus(e)
    }
}

impl From<symphonia_core::errors::Error> for OggError {
    fn from(e: symphonia_core::errors::Error) -> Self {
        Self::Vorbis(e)
    }
}

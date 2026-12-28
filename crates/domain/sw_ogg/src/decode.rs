//! The decoder of a stream, of either codec.

use crate::OggError;
use crate::head::First;
use crate::opus::Opus;
use crate::vorbis::Vorbis;

/// `value`, or silence where a stream made to do harm decodes to no number.
pub(crate) const fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// The decoder of a stream.
pub(crate) enum Decoder {
    Opus(Box<Opus>),
    Vorbis(Box<Vorbis>),
}

impl Decoder {
    /// The decoder of the stream that begins with `first`; `setup` is the setup header of a Vorbis stream.
    pub(crate) fn new(first: &First, setup: &[u8]) -> Result<Self, OggError> {
        Ok(match first {
            First::Opus(head) => Self::Opus(Box::new(Opus::new(head)?)),
            First::Vorbis(head) => Self::Vorbis(Box::new(Vorbis::new(head, setup)?)),
        })
    }

    /// Appends the samples of `packet` to `out`, the channels of each interleaved.
    pub(crate) fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), OggError> {
        match self {
            Self::Opus(opus) => opus.decode(packet, out),
            Self::Vorbis(vorbis) => vorbis.decode(packet, out),
        }
    }

    /// Goes back to before the first packet.
    pub(crate) fn reset(&mut self) {
        match self {
            Self::Opus(opus) => opus.reset(),
            Self::Vorbis(vorbis) => vorbis.reset(),
        }
    }

    /// Notes that packets are missing before the next one. Opus goes on from what it has and is right again soon; Vorbis
    /// would add the next packet to one that is not its neighbour.
    pub(crate) fn lose(&mut self) {
        if let Self::Vorbis(vorbis) = self {
            vorbis.reset();
        }
    }
}

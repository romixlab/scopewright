//! The packets of a Vorbis stream, decoded.

use crate::decode::finite;
use crate::head::VorbisHead;
use crate::{OggError, setup};
use symphonia_codec_vorbis::VorbisDecoder;
use symphonia_core::codecs::audio::well_known::CODEC_ID_VORBIS;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder as _, AudioDecoderOptions};
use symphonia_core::packet::PacketRef;
use symphonia_core::units::{Duration, Timestamp};

/// The decoder of a Vorbis stream.
pub(crate) struct Vorbis {
    decoder: VorbisDecoder,
    /// The samples of the last packet.
    pcm: Vec<f32>,
}

impl Vorbis {
    /// The decoder of the stream that begins with `head` and has the setup header `setup`.
    pub(crate) fn new(head: &VorbisHead, setup: &[u8]) -> Result<Self, OggError> {
        let setup = setup::readied(setup, head.channels.get())?;
        let headers = [head.packet.as_slice(), &setup].concat();
        let mut parameters = AudioCodecParameters::new();
        parameters.for_codec(CODEC_ID_VORBIS).with_extra_data(headers.into_boxed_slice());
        let decoder = VorbisDecoder::try_new(&parameters, &AudioDecoderOptions::default())?;
        Ok(Self { decoder, pcm: Vec::new() })
    }

    /// Forgets the packets before: the next one gives no samples, only what the one after it needs.
    pub(crate) fn reset(&mut self) {
        self.decoder.reset();
    }

    /// Appends the samples of `packet` to `out`; the first packet has none.
    pub(crate) fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), OggError> {
        let packet = PacketRef::new(0, Timestamp::ZERO, Duration::ZERO, packet);
        self.decoder.decode_ref(&packet)?.copy_to_vec_interleaved(&mut self.pcm);
        out.extend(self.pcm.iter().map(|value| finite(*value)));
        Ok(())
    }
}

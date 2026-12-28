//! The packets of an Opus stream, decoded.

use crate::OggError;
use crate::decode::finite;
use crate::head::OpusHead;
use exact_units::Count;
use exact_units::units::Sample;
use opuscule::{Channels, Decoder, Error, MsDecoder, SampleRate};

/// Most samples a packet holds: 120 ms at 48 kHz.
const PACKET_SAMPLES_MAX: Count<Sample, u16> = Count::new(5760);

/// The decoder of an Opus stream.
pub(crate) struct Opus {
    layout: MsDecoder,
    /// A decoder for each stream of a packet.
    streams: Vec<Decoder>,
    /// The samples of the last packet, as many as the longest holds.
    pcm: Vec<f32>,
    channels: usize,
    gain: f32,
}

impl Opus {
    /// The decoder of the stream that begins with `head`.
    pub(crate) fn new(head: &OpusHead) -> Result<Self, OggError> {
        let channels = usize::from(head.channels.get());
        let (streams, coupled) = head.streams;
        let layout = MsDecoder::new(channels, usize::from(streams), usize::from(coupled), &head.mapping)?;
        let decibels = f64::from(head.gain_q8) / 256.0;
        let mut opus = Self {
            layout,
            streams: Vec::new(),
            pcm: vec![0.0; usize::from(PACKET_SAMPLES_MAX.get()) * channels],
            channels,
            gain: libm::pow(10.0, decibels / 20.0) as f32,
        };
        opus.reset();
        Ok(opus)
    }

    /// Forgets the packets before.
    pub(crate) fn reset(&mut self) {
        let layouts = (0..self.layout.nb_streams()).map(|stream| self.layout.stream_channels(stream));
        self.streams = layouts.map(|channels: Channels| Decoder::new(SampleRate::Hz48000, channels)).collect();
    }

    /// Appends the samples of `packet` to `out`.
    pub(crate) fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), OggError> {
        // the decoder would make up sound for a packet without bytes
        if packet.is_empty() {
            return Err(Error::InvalidPacket.into());
        }
        let samples = self.layout.decode(&mut self.streams, Some(packet), &mut self.pcm, false)?;
        out.extend(self.pcm.iter().take(samples * self.channels).map(|value| finite(value * self.gain)));
        Ok(())
    }
}

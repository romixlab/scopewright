//! Sound in packets: the packets of a file, decoded one after the other and put in their places, without the silence the
//! encoder added.

use crate::error::SoundFileError;
use crate::head::Damage;
use crate::input::Input;
use crate::mpeg::Frames;
use crate::sample::SampleValue;
use crate::table::Table;
use eventfull_sound::SoundShape;
use exact_units::units::{Item, Sample};
use exact_units::{Bytes, Count, Index};
use std::io;
use symphonia_bundle_mp3::MpaDecoder;
use symphonia_codec_aac::AacDecoder;
use symphonia_codec_alac::AlacDecoder;
use symphonia_core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_ALAC, CODEC_ID_MP3};
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::packet::PacketRef;
use symphonia_core::units::{Duration, Timestamp};

/// Most packets, and places without one, a step passes.
const PACKETS_PER_STEP_MAX: Count<Item, u32> = Count::new(8);
/// Most bytes of a packet: far over any real one, the largest being one of Apple Lossless that did not shrink.
pub(crate) const PACKET_MAX: Bytes<u32> = Bytes::new(1 << 20);

/// What a file gives when asked for its next packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// The bytes of a packet, and where its sound belongs.
    Packet(Place),
    /// Something without sound was passed; there may be more.
    Passed,
    /// The file is over.
    End,
}

/// Where the sound of a packet belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// Its first sample, counted from the first packet's.
    pub(crate) first: Index<Sample, u64>,
    /// How many it has.
    pub(crate) samples: Count<Sample, u32>,
}

/// Where the packets of a file come from.
#[derive(Debug)]
pub(crate) enum Packets {
    /// A table of the file lists them.
    Listed(Table),
    /// They follow each other, each with a header.
    Framed(Frames),
}

impl Packets {
    fn next(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next> {
        match self {
            Self::Listed(table) => table.next(input, damage, bytes),
            Self::Framed(frames) => frames.next(input, damage, bytes),
        }
    }
}

/// The part of the decoded sound that is the file's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// Samples of the encoder's before it.
    pub(crate) skipped: Count<Sample, u64>,
    /// Its samples; none where the file does not say.
    pub(crate) samples: Option<Count<Sample, u64>>,
}

impl Kept {
    /// The sample after the last one, counted from the first packet's.
    fn end(self) -> u64 {
        self.samples.map_or(u64::MAX, |samples| self.skipped.get().saturating_add(samples.get()))
    }
}

/// Which decoder reads the packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Codec {
    Mp3,
    Aac,
    Alac,
}

/// The decoder of `codec`, set up by the `config` the file holds for it.
pub(crate) fn decoder(codec: Codec, config: &[u8]) -> Result<Box<dyn AudioDecoder>, SoundFileError> {
    let options = AudioDecoderOptions::default();
    let mut params = AudioCodecParameters::new();
    params.with_extra_data(config.into());
    Ok(match codec {
        Codec::Mp3 => Box::new(MpaDecoder::try_new(params.for_codec(CODEC_ID_MP3), &options)?),
        Codec::Aac => Box::new(AacDecoder::try_new(params.for_codec(CODEC_ID_AAC), &options)?),
        Codec::Alac => Box::new(AlacDecoder::try_new(params.for_codec(CODEC_ID_ALAC), &options)?),
    })
}

/// Sound in packets.
pub(crate) struct Coded {
    packets: Packets,
    decoder: Box<dyn AudioDecoder>,
    shape: SoundShape,
    kept: Kept,
    /// The sample after the last one given, counted from the first packet's.
    reached: Index<Sample, u64>,
    bytes: Vec<u8>,
}

/// The samples of a step, `T` each value.
struct Step<'a, T> {
    out: &'a mut Vec<T>,
    /// The samples of one packet.
    block: Vec<T>,
    /// The first sample of `out`; none while it is empty.
    first: Option<u64>,
}

impl Coded {
    /// The sound of `packets`, which `decoder` turns into samples of `shape`; of them those of `kept` are the file's.
    pub(crate) fn new(packets: Packets, decoder: Box<dyn AudioDecoder>, shape: SoundShape, kept: Kept) -> Self {
        Self {
            packets,
            decoder,
            shape,
            kept,
            reached: Index::new(0),
            bytes: Vec::new(),
        }
    }

    /// About how many samples a file of `len` holds: as many as its packets.
    pub(crate) fn about(&self, len: Bytes<u64>) -> Count<Sample, u64> {
        match &self.packets {
            Packets::Listed(table) => table.samples(),
            Packets::Framed(frames) => frames.about(len),
        }
    }

    /// Goes back to the first sample.
    pub(crate) fn rewind(&mut self) {
        match &mut self.packets {
            Packets::Listed(table) => table.seek(Index::new(0)),
            Packets::Framed(frames) => frames.rewind(),
        }
        self.decoder.reset();
        self.reached = Index::new(0);
    }

    /// Goes to the packet that holds the sample `to`, or one before it, so the decoder has what that one builds on: false
    /// where the file does not say where its packets are.
    pub(crate) fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        let Packets::Listed(table) = &mut self.packets else { return false };
        let to = to.get().saturating_add(self.kept.skipped.get());
        table.seek(Index::new(to));
        self.decoder.reset();
        self.reached = Index::new(to);
        true
    }

    /// Replaces `out` with the samples of the next packets: the index of the first, or none at the end. Empty where the
    /// step found none. An index past the end of the last block is a hole.
    pub(crate) fn next_block<T: SampleValue>(
        &mut self,
        input: &mut Input,
        damage: &mut Damage,
        out: &mut Vec<T>,
    ) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        out.clear();
        let mut step = Step { out, block: Vec::new(), first: None };
        for _ in 0..PACKETS_PER_STEP_MAX.get() {
            if self.reached.get() >= self.kept.end() {
                return Ok(self.index_of(step.first));
            }
            let next = match self.packets.next(input, damage, &mut self.bytes) {
                Ok(next) => next,
                Err(e) if step.first.is_none() => return Err(e.into()),
                // what was read goes out first; the next step asks for the same packet and tells the error
                Err(_) => break,
            };
            let is_whole = match next {
                Next::End => {
                    damage.is_cut |= self.kept.samples.is_some() && self.reached.get() < self.kept.end();
                    return Ok(self.index_of(step.first));
                }
                Next::Passed => false,
                Next::Packet(place) => self.decode(place, damage, &mut step),
            };
            if !is_whole && step.first.is_some() {
                break;
            }
        }
        let reached = self.reached.get().max(self.kept.skipped.get());
        Ok(self.index_of(Some(step.first.unwrap_or(reached))))
    }

    /// The index in the file's own sound of the sample `first`, counted from the first packet's.
    fn index_of(&self, first: Option<u64>) -> Option<Index<Sample, u64>> {
        first.map(|first| Index::new(first.saturating_sub(self.kept.skipped.get())))
    }

    /// Appends the sound of the packet read last, which belongs at `place`, to `step`: whether all of it was there.
    fn decode<T: SampleValue>(&mut self, place: Place, damage: &mut Damage, step: &mut Step<'_, T>) -> bool {
        let first = place.first.get();
        let samples = place.samples.get();
        let duration = Duration::new(u64::from(samples));
        let packet = PacketRef::new(0, Timestamp::ZERO, duration, &self.bytes);
        let end = first.saturating_add(u64::from(samples));
        // also where nothing comes out: the packets after it have their own places
        let from = first.max(self.reached.get()).max(self.kept.skipped.get());
        self.reached = Index::new(end.max(self.reached.get()));
        let channels = usize::from(self.shape.channels.get());
        let decoded = match self.decoder.decode_ref(&packet) {
            Ok(buffer) if is_of(self.shape, buffer.spec()) => {
                T::of_buffer(&buffer, &mut step.block);
                step.block.len() / channels
            }
            // a sound of another shape has no place in this one
            Ok(_) | Err(_) => 0,
        };
        // the last packet of a sound may be a short one
        let expected = end.min(self.kept.end());
        let to = first.saturating_add(decoded as u64).min(expected);
        let is_whole = to >= expected;
        if !is_whole {
            damage.lose();
        }
        if from < to {
            let range = (from - first) as usize * channels..(to - first) as usize * channels;
            step.out.extend_from_slice(step.block.get(range).unwrap_or_default());
            step.first.get_or_insert(from);
        }
        is_whole
    }
}

/// Whether the decoder's `spec` is of `shape`.
fn is_of(shape: SoundShape, spec: &symphonia_core::audio::AudioSpec) -> bool {
    spec.rate() == shape.rate.get() && spec.channels().count() == usize::from(shape.channels.get())
}

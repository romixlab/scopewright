//! The first header of a stream: which codec it holds, its rate and channels.

use crate::OggError;
use exact_units::units::{Channel, Sample};
use exact_units::{Count, Hz, Range};

/// The channels of a stream that is read: at most those both codecs give a place.
pub(crate) type Channels = Count<Channel, u8, Range<1, 8>>;
/// The magic of an Opus stream's first header.
const OPUS: &[u8] = b"OpusHead";
/// The magic of a Vorbis stream's first header.
const VORBIS: &[u8] = b"\x01vorbis";
/// The rate every Opus stream decodes at.
const OPUS_RATE: Hz<u32> = Hz::new(48_000);

/// What else an Ogg file may hold, by the magic of its first header.
const OTHERS: [(&[u8], &str); 5] = [
    (b"\x7fFLAC", "FLAC"),
    (b"Speex   ", "Speex"),
    (b"\x80theora", "a Theora film"),
    (b"PCM     ", "PCM"),
    (b"\x01video", "a film"),
];

/// The codec of a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// Opus.
    Opus,
    /// Vorbis.
    Vorbis,
}

/// The first header of a sound stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum First {
    Opus(OpusHead),
    Vorbis(VorbisHead),
}

impl First {
    /// The first header of a stream in `packet`; none for a stream of no Opus and no Vorbis.
    pub(crate) fn read(packet: &[u8]) -> Option<Result<Self, OggError>> {
        if let Some(head) = packet.strip_prefix(OPUS) {
            return Some(OpusHead::read(head).map(Self::Opus));
        }
        let head = packet.strip_prefix(VORBIS)?;
        Some(VorbisHead::read(packet, head).map(Self::Vorbis))
    }

    pub(crate) const fn codec(&self) -> Codec {
        match self {
            Self::Opus(_) => Codec::Opus,
            Self::Vorbis(_) => Codec::Vorbis,
        }
    }

    pub(crate) const fn rate(&self) -> Hz<u32> {
        match self {
            Self::Opus(_) => OPUS_RATE,
            Self::Vorbis(head) => head.rate,
        }
    }

    pub(crate) const fn channels(&self) -> Channels {
        match self {
            Self::Opus(head) => head.channels,
            Self::Vorbis(head) => head.channels,
        }
    }

    /// Samples to leave out at the start; none for Vorbis, which has no such field.
    pub(crate) const fn pre_skip(&self) -> Option<Count<Sample, u16>> {
        match self {
            Self::Opus(head) => Some(head.pre_skip),
            Self::Vorbis(_) => None,
        }
    }
}

/// What a stream that begins with `packet` holds, neither Opus nor Vorbis; none where it is not known.
pub(crate) fn other(packet: &[u8]) -> Option<&'static str> {
    OTHERS.iter().find(|(magic, _)| packet.starts_with(magic)).map(|(_, name)| *name)
}

/// `count` as the channels of a stream that is read.
fn channels(count: Count<Channel, u8>) -> Result<Channels, OggError> {
    if count.get() == 0 {
        return Err(OggError::Header("it has no channels"));
    }
    Channels::try_new(count.get()).ok().ok_or(OggError::Channels(count))
}

/// The first header of an Opus stream (RFC 7845, section 5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpusHead {
    pub(crate) channels: Channels,
    pub(crate) pre_skip: Count<Sample, u16>,
    /// The gain to apply, in 1/256 dB.
    pub(crate) gain_q8: i16,
    /// How many streams each packet holds, and how many of them are stereo.
    pub(crate) streams: (u8, u8),
    /// Which decoded channel each channel takes, in the order of a WAV file; 255 is silence.
    pub(crate) mapping: Vec<u8>,
}

impl OpusHead {
    /// The header in `head`, what follows its magic.
    fn read(head: &[u8]) -> Result<Self, OggError> {
        let [version, count, skip_0, skip_1, _, _, _, _, gain_0, gain_1, family, layout @ ..] = head else {
            return Err(OggError::Header("it is too short"));
        };
        // the high half is the version that changes what the fields mean
        if version >> 4 != 0 {
            return Err(OggError::Header("its version is not known"));
        }
        let channels = channels(Count::new(*count))?;
        let (streams, mapping) = match (family, layout) {
            (0, _) if *count <= 2 => ((1, count - 1), (0..*count).collect()),
            (1 | 255, [streams, coupled, mapping @ ..]) => {
                let mapping = mapping.get(..usize::from(*count)).ok_or(OggError::Header("it is too short"))?;
                let mapping = if *family == 1 { wav_order(mapping) } else { mapping.to_vec() };
                ((*streams, *coupled), mapping)
            }
            (0, _) => return Err(OggError::Header("it has more channels than its layout")),
            (1 | 255, _) => return Err(OggError::Header("it is too short")),
            _ => return Err(OggError::Header("its layout of channels is not known")),
        };
        // more streams than channels would decode what nobody hears
        if u16::from(streams.0) + u16::from(streams.1) > u16::from(*count) {
            return Err(OggError::Header("it has more streams than channels"));
        }
        Ok(Self {
            channels,
            pre_skip: Count::new(u16::from_le_bytes([*skip_0, *skip_1])),
            gain_q8: i16::from_le_bytes([*gain_0, *gain_1]),
            streams,
            mapping,
        })
    }
}

/// `mapping`, in the order Vorbis and Opus give their channels, in the order of a WAV file.
fn wav_order(mapping: &[u8]) -> Vec<u8> {
    let order: &[usize] = match mapping.len() {
        3 => &[0, 2, 1],
        5 => &[0, 2, 1, 3, 4],
        6 => &[0, 2, 1, 5, 3, 4],
        7 => &[0, 2, 1, 6, 5, 3, 4],
        8 => &[0, 2, 1, 7, 5, 6, 3, 4],
        _ => return mapping.to_vec(),
    };
    order.iter().filter_map(|from| mapping.get(*from).copied()).collect()
}

/// The first header of a Vorbis stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VorbisHead {
    pub(crate) channels: Channels,
    rate: Hz<u32>,
    /// The whole packet, which the decoder reads itself.
    pub(crate) packet: Vec<u8>,
}

impl VorbisHead {
    /// The header `packet`, and `head`, what follows its magic.
    fn read(packet: &[u8], head: &[u8]) -> Result<Self, OggError> {
        let [_, _, _, _, count, rate_0, rate_1, rate_2, rate_3, ..] = head else {
            return Err(OggError::Header("it is too short"));
        };
        let rate = u32::from_le_bytes([*rate_0, *rate_1, *rate_2, *rate_3]);
        if rate == 0 {
            return Err(OggError::Header("its rate is 0"));
        }
        Ok(Self {
            channels: channels(Count::new(*count))?,
            rate: Hz::new(rate),
            packet: packet.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Codec, First, OggError};

    fn opus(channels: u8, family: u8, layout: &[u8]) -> Result<First, OggError> {
        let mut packet = b"OpusHead\x01".to_vec();
        packet.extend_from_slice(&[channels, 0x38, 0x01, 0x80, 0xbb, 0, 0, 0, 0xff, family]);
        packet.extend_from_slice(layout);
        First::read(&packet).expect("an Opus stream")
    }

    #[test]
    fn a_stereo_stream_is_one_coupled_stream() {
        let Ok(First::Opus(head)) = opus(2, 0, &[]) else {
            panic!("it reads")
        };
        assert_eq!((head.streams, head.mapping.as_slice()), ((1, 1), &[0, 1][..]));
        assert_eq!((head.pre_skip.get(), head.gain_q8), (312, -256), "312 samples, -1 dB");
    }

    #[test]
    fn six_channels_come_in_the_order_of_a_wav_file() {
        // left, centre, right, rear left, rear right, bass, as a stream of 5.1 maps them
        let Ok(First::Opus(head)) = opus(6, 1, &[4, 2, 0, 4, 1, 2, 3, 5]) else {
            panic!("it reads")
        };
        assert_eq!(head.mapping, [0, 1, 4, 5, 2, 3], "left, right, centre, bass, rear left, rear right");
    }

    #[test]
    fn a_layout_that_does_not_fit_is_refused() {
        let layouts: [(u8, u8, &[u8]); 5] = [
            (0, 0, &[]),
            (3, 0, &[]),
            (1, 2, &[1, 0, 0]),
            (3, 1, &[2, 1, 0]),
            (1, 1, &[200, 0, 0]),
        ];
        for (channels, family, layout) in layouts {
            assert!(
                matches!(opus(channels, family, layout), Err(OggError::Header(_))),
                "{channels} channels, family {family}"
            );
        }
        assert!(matches!(opus(9, 255, &[9, 0]), Err(OggError::Channels(n)) if n.get() == 9));
    }

    #[test]
    fn a_vorbis_stream_says_its_rate_and_channels() {
        let packet = b"\x01vorbis\0\0\0\0\x02\x44\xac\0\0";
        let head = First::read(packet).expect("a Vorbis stream").expect("it reads");
        assert_eq!((head.codec(), head.rate().get(), head.channels().get()), (Codec::Vorbis, 44_100, 2));
        assert!(First::read(b"\x01vorbis\0").expect("a Vorbis stream").is_err(), "cut");
        assert!(First::read(b"Speex   1.2").is_none());
    }
}

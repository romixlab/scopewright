//! What the decoders of AAC and Apple Lossless need to know of a sound, as MP4 and CAF files hold it.

use crate::error::SoundFileError;
use crate::input::{be32, field};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Sample};
use exact_units::{Bytes, Count};

/// Samples of a packet of AAC.
pub(crate) const AAC_SAMPLES: Count<Sample, u32> = Count::new(1024);
/// Bytes of the settings of Apple Lossless.
const ALAC_LEN: Bytes<u32> = Bytes::new(24);
/// Most descriptors looked at.
const DESCRIPTORS_MAX: u32 = 16;

/// The settings of an AAC sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Aac {
    pub(crate) shape: SoundShape,
    /// What the decoder takes.
    pub(crate) config: Vec<u8>,
}

/// The settings of an Apple Lossless sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Alac {
    pub(crate) shape: SoundShape,
    /// Samples of a packet; the last may have fewer.
    pub(crate) samples: Count<Sample, u32>,
    /// Bits of a value.
    pub(crate) bits: Count<Bit, u32>,
    /// What the decoder takes.
    pub(crate) config: Vec<u8>,
}

/// The settings `descriptor`, an MPEG-4 stream's, holds for AAC in a `container`: an error names any other codec.
pub(crate) fn of_stream(container: &'static str, descriptor: &[u8]) -> Result<Aac, SoundFileError> {
    let (mut rest, mut object) = (descriptor, None);
    for _ in 0..DESCRIPTORS_MAX {
        let Some((tag, len, body)) = descriptor_head(rest) else { break };
        // each holds the next one after some fields of its own
        rest = match tag {
            // of a stream: its id, then flags for three fields that may follow
            3 => {
                let flags = body.get(2).copied().unwrap_or(0);
                let url = if flags & 0x40 != 0 {
                    1 + usize::from(body.get(3).copied().unwrap_or(0))
                } else {
                    0
                };
                let fields = [(0x80, 2), (0x20, 2)].iter().filter(|(flag, _)| flags & flag != 0);
                body.get(3 + url + fields.map(|(_, len)| len).sum::<usize>()..).unwrap_or_default()
            }
            // of a decoder: the codec, then buffer sizes and bitrates
            4 => {
                object = body.first().copied();
                body.get(13..).unwrap_or_default()
            }
            5 if matches!(object, Some(0x40 | 0x66..=0x68)) => {
                return of_aac(container, body.get(..len.get() as usize).unwrap_or(body));
            }
            _ => body.get(len.get() as usize..).unwrap_or_default(),
        };
    }
    Err(match object {
        None | Some(0x40 | 0x66..=0x68) => SoundFileError::header(container, "it does not say how its AAC is set up"),
        Some(object) => SoundFileError::codec(container, stream_name(object)),
    })
}

/// The tag, the length and the rest of the descriptor `bytes` begin with.
fn descriptor_head(bytes: &[u8]) -> Option<(u8, Bytes<u32>, &[u8])> {
    let (tag, mut rest) = bytes.split_first()?;
    let mut len = 0u32;
    // 7 bits a byte, 4 bytes at most
    for _ in 0..4 {
        let (byte, after) = rest.split_first()?;
        rest = after;
        len = len << 7 | u32::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            break;
        }
    }
    Some((*tag, Bytes::new(len), rest))
}

/// The codec an MPEG-4 stream names by `object`.
fn stream_name(object: u8) -> String {
    match object {
        0x69 | 0x6b => "MP3".to_owned(),
        0xa5 => "AC-3".to_owned(),
        0xa6 => "E-AC-3".to_owned(),
        0xa9..=0xac => "DTS".to_owned(),
        0xad => "Opus".to_owned(),
        0xdd => "Vorbis".to_owned(),
        _ => format!("the codec 0x{object:02x}"),
    }
}

/// Bits read one after the other.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next `count` bits, at most 32; none past the end.
    fn take(&mut self, count: Count<Bit, u32>) -> Option<u32> {
        (0..count.get()).try_fold(0, |value, _| {
            let byte = self.bytes.get(self.at / 8)?;
            let bit = byte >> (7 - self.at % 8) & 1;
            self.at += 1;
            Some(value << 1 | u32::from(bit))
        })
    }

    /// The next number of an object's type.
    fn object(&mut self) -> Option<u32> {
        match self.take(Count::new(5))? {
            31 => Some(32 + self.take(Count::new(6))?),
            object => Some(object),
        }
    }

    /// The next sample rate.
    fn rate(&mut self) -> Option<u32> {
        const RATES: [u32; 13] = [
            96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8000, 7350,
        ];
        match self.take(Count::new(4))? {
            15 => self.take(Count::new(24)),
            index => RATES.get(index as usize).copied(),
        }
    }
}

/// The settings `config` holds for AAC-LC of one or two channels: an error names any other kind of AAC.
pub(crate) fn of_aac(container: &'static str, config: &[u8]) -> Result<Aac, SoundFileError> {
    let short = || SoundFileError::header(container, "the set-up of its AAC is cut");
    let codec = |name: &str| SoundFileError::codec(container, name);
    let mut bits = Bits { bytes: config, at: 0 };
    let object = bits.object().ok_or_else(short)?;
    if object != 2 {
        return Err(codec(&aac_name(object)));
    }
    let rate = bits.rate().and_then(NonZeroU32::new).ok_or_else(short)?;
    let channels = aac_channels(container, bits.take(Count::new(4)).ok_or_else(short)?)?;
    if bits.take(Count::new(1)).ok_or_else(short)? == 1 {
        return Err(codec("AAC of 960 samples a packet"));
    }
    if is_high_efficiency(bits) {
        return Err(codec("HE-AAC"));
    }
    Ok(Aac { shape: SoundShape { rate, channels }, config: config.to_vec() })
}

/// The channels of the layout AAC numbers `layout`: one or two.
fn aac_channels(container: &'static str, layout: u32) -> Result<NonZeroU16, SoundFileError> {
    match layout {
        1 => Ok(NonZeroU16::MIN),
        2 => Ok(NonZeroU16::MIN.saturating_add(1)),
        0 => Err(SoundFileError::codec(container, "AAC with a layout of channels of its own")),
        _ => Err(SoundFileError::codec(container, "AAC of more than 2 channels")),
    }
}

/// Whether what follows in `bits` adds the high band of HE-AAC to a sound that says it is AAC-LC.
fn is_high_efficiency(mut bits: Bits<'_>) -> bool {
    let mut read = || {
        // the delay of a core coder
        if bits.take(Count::new(1))? == 1 {
            bits.take(Count::new(14))?;
        }
        bits.take(Count::new(1))?;
        Some(bits.take(Count::new(11))? == 0x2b7 && bits.object()? == 5 && bits.take(Count::new(1))? == 1)
    };
    read().unwrap_or(false)
}

/// The kind of AAC, or of other MPEG-4 sound, whose number is `object`.
fn aac_name(object: u32) -> String {
    match object {
        1 => "AAC Main".to_owned(),
        3 => "AAC-SSR".to_owned(),
        4 => "AAC-LTP".to_owned(),
        5 | 29 => "HE-AAC".to_owned(),
        23 => "AAC-LD".to_owned(),
        39 => "AAC-ELD".to_owned(),
        42 => "xHE-AAC".to_owned(),
        _ => format!("MPEG-4 sound of type {object}"),
    }
}

/// The settings `cookie` holds for Apple Lossless, maybe behind the heads of the boxes QuickTime wraps it in.
pub(crate) fn of_alac(container: &'static str, cookie: &[u8]) -> Result<Alac, SoundFileError> {
    let wrong = |why| SoundFileError::header(container, why);
    let short = || wrong("the set-up of its Apple Lossless is cut");
    let mut cookie = cookie;
    for name in [*b"frma", *b"alac"] {
        if field(cookie, 4) == Some(name) {
            cookie = cookie.get(12..).unwrap_or_default();
        }
    }
    let settings = cookie.get(..ALAC_LEN.get() as usize).ok_or_else(short)?;
    let samples = be32(settings, 0).ok_or_else(short)?;
    let bits = field::<1>(settings, 5).ok_or_else(short)?;
    let channels = field::<1>(settings, 9).ok_or_else(short)?;
    let channels = NonZeroU16::new(u16::from(channels[0])).ok_or_else(|| wrong("it has no channels"))?;
    let rate = be32(settings, 20).and_then(NonZeroU32::new).ok_or_else(|| wrong("it has no sample rate"))?;
    Ok(Alac {
        shape: SoundShape { rate, channels },
        samples: Count::new(samples),
        bits: Count::new(u32::from(bits[0])),
        config: cookie.to_vec(),
    })
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::{of_aac, of_alac, of_stream};

    #[test]
    fn a_kind_of_aac_that_is_not_read_is_named() {
        let error = |config: &[u8]| of_aac("MP4", config).err().map(|e| e.to_string());
        // 44.1 kHz, both channels; with the extension that says there is no high band
        assert_eq!(error(&[0x12, 0x10]), None);
        assert_eq!(error(&[0x12, 0x10, 0x56, 0xe5, 0x00]), None);
        for (config, name) in [
            (&[0x13, 0x90, 0x56, 0xe5, 0xa0][..], "HE-AAC"),
            (&[0x2b, 0x92, 0x08, 0x00], "HE-AAC"),
            (&[0xeb, 0x8a, 0x08, 0x00], "HE-AAC"),
            (&[0x0a, 0x10], "AAC Main"),
            (&[0x12, 0x30], "AAC of more than 2 channels"),
            (&[0x12, 0x14], "AAC of 960 samples a packet"),
        ] {
            assert_eq!(error(config), Some(format!("the MP4 file holds {name}, which is not read")), "{config:02x?}");
        }
        assert!(error(&[0x12]).is_some_and(|e| e.contains("cut")));
    }

    #[test]
    fn a_stream_says_its_codec() {
        let stream = |object: u8| {
            let decoder = [&[4, 0x80, 0x80, 0x80, 17, object][..], &[0; 12], &[5, 2, 0x12, 0x10]].concat();
            [&[3, 22, 0, 1, 0][..], &decoder].concat()
        };
        let aac = of_stream("MP4", &stream(0x40)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((aac.shape.rate.get(), aac.shape.channels.get(), aac.config), (44_100, 2, vec![0x12, 0x10]));
        let error = of_stream("MP4", &stream(0xa5)).expect_err("another codec");
        assert_eq!(error.to_string(), "the MP4 file holds AC-3, which is not read");
        for len in 0..stream(0x40).len() {
            assert!(of_stream("MP4", &stream(0x40)[..len]).is_err(), "cut at {len}");
        }
    }

    #[test]
    fn a_wrapped_cookie_is_the_same_cookie() {
        let mut cookie = vec![
            0, 0, 0x10, 0, 0, 24, 40, 10, 14, 2, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xac, 0x44,
        ];
        let alac = of_alac("CAF", &cookie).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((alac.shape.rate.get(), alac.samples.get(), alac.bits.get()), (44_100, 4096, 24));
        let wrapped = [&b"\0\0\0\x0cfrmaalac\0\0\0\x24alac\0\0\0\0"[..], &cookie].concat();
        assert_eq!(of_alac("CAF", &wrapped).unwrap_or_else(|e| panic!("{e}")), alac);
        cookie.pop();
        assert!(of_alac("CAF", &cookie).is_err());
    }
}

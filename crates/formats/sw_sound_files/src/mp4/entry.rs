//! How the sound of a track is stored: the box `stsd`.

use super::CONTAINER;
use super::boxes::inside;
use crate::caf::encoding_of;
use crate::coded::Codec;
use crate::config::{AAC_SAMPLES, of_alac, of_stream};
use crate::error::SoundFileError;
use crate::head::Encoding;
use crate::input::{be16, be32, field};
use core::num::NonZeroU32;
use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Sample};
use exact_units::{Bytes, Count};

/// Bytes before the first entry.
const HEAD_LEN: Bytes<u32> = Bytes::new(8);
/// Bytes of an entry before the boxes in it.
const ENTRY_LEN: Bytes<u32> = Bytes::new(36);
/// The rate of the sound with its high band, in rates of that without.
const HIGH_BAND: NonZeroU32 = NonZeroU32::new(2).expect("not zero");
/// Codecs that are not read, by name.
const UNREAD: [([u8; 4], &str); 23] = [
    (*b"enca", "sound locked by DRM"),
    (*b"drms", "sound locked by DRM"),
    (*b"ac-3", "AC-3"),
    (*b"ec-3", "E-AC-3"),
    (*b"ac-4", "AC-4"),
    (*b"Opus", "Opus"),
    (*b"fLaC", "FLAC"),
    (*b".mp3", "MP3"),
    (*b"samr", "AMR"),
    (*b"sawb", "AMR"),
    (*b"dtsc", "DTS"),
    (*b"dtse", "DTS"),
    (*b"dtsh", "DTS"),
    (*b"dtsl", "DTS"),
    (*b"twos", "PCM"),
    (*b"sowt", "PCM"),
    (*b"lpcm", "PCM"),
    (*b"in24", "PCM"),
    (*b"in32", "PCM"),
    (*b"fl32", "PCM"),
    (*b"fl64", "PCM"),
    (*b"ipcm", "PCM"),
    (*b"fpcm", "PCM"),
];

/// How the sound of a track is stored.
#[derive(Debug)]
pub(super) struct Entry {
    pub(super) codec: Codec,
    pub(super) shape: SoundShape,
    /// Samples of a packet; the last may have fewer.
    pub(super) samples: Count<Sample, u32>,
    /// Bits of a value; none for a lossy codec.
    pub(super) bits: Option<Count<Bit, u32>>,
    /// What the decoder takes.
    pub(super) config: Vec<u8>,
}

impl Entry {
    /// The first entry of `description`, a `stsd`.
    ///
    /// # Errors
    ///
    /// Names a codec that is not read.
    pub(super) fn read(description: &[u8]) -> Result<Self, SoundFileError> {
        let entry = description.get(HEAD_LEN.get() as usize..).ok_or_else(short)?;
        match &field(entry, 4).ok_or_else(short)? {
            b"alac" => Self::alac(entry),
            b"mp4a" => Self::aac(entry),
            code => Err(SoundFileError::unread(CONTAINER, *code, &UNREAD)),
        }
    }

    fn alac(entry: &[u8]) -> Result<Self, SoundFileError> {
        let alac = of_alac(CONTAINER, set_up(entry, *b"alac")?)?;
        Ok(Self {
            codec: Codec::Alac,
            shape: alac.shape,
            samples: alac.samples,
            bits: Some(alac.bits),
            config: alac.config,
        })
    }

    fn aac(entry: &[u8]) -> Result<Self, SoundFileError> {
        let aac = of_stream(CONTAINER, set_up(entry, *b"esds")?)?;
        // a high band that the settings do not tell of shows in the rate of the entry, which version 2 says elsewhere
        let is_short = be16(entry, 16).is_some_and(|version| version < 2);
        let rate = be32(entry, 32).filter(|_| is_short).map_or(0, |rate| rate >> 16);
        if NonZeroU32::new(rate) == Some(aac.shape.rate.saturating_mul(HIGH_BAND)) {
            return Err(SoundFileError::codec(CONTAINER, "HE-AAC"));
        }
        Ok(Self {
            codec: Codec::Aac,
            shape: aac.shape,
            samples: AAC_SAMPLES,
            bits: None,
            config: aac.config,
        })
    }

    /// The codec by a short name.
    pub(super) const fn name(&self) -> &'static str {
        match self.codec {
            Codec::Mp3 => "mp3",
            Codec::Aac => "aac",
            Codec::Alac => "alac",
            Codec::Flac => "flac",
        }
    }

    /// Whether the encoder adds no silence.
    pub(super) fn is_exact(&self) -> bool {
        self.codec == Codec::Alac
    }

    /// How its samples come out.
    pub(super) fn encoding(&self) -> Encoding {
        self.bits.map_or(Encoding::Float32, encoding_of)
    }
}

/// The error of a description that ends early.
const fn short() -> SoundFileError {
    SoundFileError::header(CONTAINER, "the description of its sound is cut")
}

/// What the box `name` of `entry` holds for the decoder, after its version.
fn set_up(entry: &[u8], name: [u8; 4]) -> Result<&[u8], SoundFileError> {
    // QuickTime has two longer entries
    let version = be16(entry, 16).ok_or_else(short)?;
    let more = [0, 16, 36]
        .get(usize::from(version))
        .ok_or(SoundFileError::header(CONTAINER, "its version is unknown"))?;
    let boxes = entry.get(ENTRY_LEN.get() as usize + more..).ok_or_else(short)?;
    let wrapped = inside(boxes, *b"wave").unwrap_or_default();
    let found = inside(boxes, name).or_else(|| inside(wrapped, name));
    found.and_then(|inside| inside.get(4..)).ok_or_else(short)
}

#[cfg(test)]
mod tests {
    use super::Entry;

    /// A description with an entry `codec` of `rate`, and `boxes` in it.
    fn description(codec: [u8; 4], rate: u16, boxes: &[u8]) -> Vec<u8> {
        let head = [&[0; 12][..], &codec, &[0; 24], &rate.to_be_bytes(), &[0; 2]].concat();
        [&head, boxes].concat()
    }

    #[test]
    fn a_codec_that_is_not_read_is_named() {
        let error = |codec, rate, boxes: &[u8]| Entry::read(&description(codec, rate, boxes)).err().map(|e| e.to_string());
        let named = |name| Some(format!("the MP4 file holds {name}, which is not read"));
        assert_eq!(error(*b"enca", 0, b""), named("sound locked by DRM"));
        assert_eq!(error(*b"ac-3", 0, b""), named("AC-3"));
        assert_eq!(error(*b"zz\0z", 0, b""), named(r"the codec `zz\x00z`"));
        // AAC-LC of 22.05 kHz
        let stream = b"\0\0\0\x25esds\0\0\0\0\x03\x17\0\x01\0\x04\x12\x40\0\0\0\0\0\0\0\0\0\0\0\0\x05\x02\x13\x90";
        assert_eq!(error(*b"mp4a", 22_050, stream), None);
        assert_eq!(error(*b"mp4a", 44_100, stream), named("HE-AAC"));
        assert!(error(*b"mp4a", 22_050, b"").is_some_and(|e| e.contains("cut")));
    }
}

//! The same short sound in a file of each format, made by ffmpeg and lame.
//!
//! It is silence with one click, then a sine of 1 kHz at half of full scale. Of two channels the right one has the click too, and the sine at a quarter. How each was made:
//! `clips/files/README.md`.

use exact_units::units::Sample;
use exact_units::{Count, Hz, Index};

/// A file, and what it holds.
#[derive(Debug, Clone, Copy)]
pub struct File {
    /// Its name; the extension is the usual one of its format.
    pub name: &'static str,
    /// The file.
    pub bytes: &'static [u8],
    /// The container, as its reader names it.
    pub container: &'static str,
    /// The codec, as its reader names it.
    pub codec: &'static str,
    /// Its rate.
    pub rate: Hz<u32>,
    /// Its channels.
    pub channels: u8,
    /// Its samples of each channel.
    pub samples: Count<Sample, u32>,
    /// The sample of the click, at 0.9 of full scale.
    pub click: Index<Sample, u32>,
    /// The first sample of the sine.
    pub tone: Index<Sample, u32>,
    /// Whether its codec loses nothing.
    pub is_exact: bool,
}

/// What a file holds: rate, samples, click, first sample of the sine.
type Sound = (u32, u32, u32, u32);

/// 0.25 s at 44.1 kHz.
const CODED: Sound = (44_100, 11_025, 2000, 5000);
/// 0.2 s at 22.05 kHz.
const LOSSLESS: Sound = (22_050, 4410, 1000, 2500);
/// 0.1 s at 8 kHz.
const PLAIN: Sound = (8000, 800, 200, 400);

const fn file(
    (name, bytes): (&'static str, &'static [u8]),
    (container, codec): (&'static str, &'static str),
    channels: u8,
    (rate, samples, click, tone): Sound,
) -> File {
    File {
        name,
        bytes,
        container,
        codec,
        rate: Hz::new(rate),
        channels,
        samples: Count::new(samples),
        click: Index::new(click),
        tone: Index::new(tone),
        is_exact: !matches!(codec.as_bytes(), b"mp3" | b"aac" | b"pcm_mulaw"),
    }
}

/// The clip `clips/files/NAME`.
macro_rules! clip {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../clips/files/", $name)))
    };
}

/// MP3 of 128 kbit/s, both channels, with an ID3 tag whose title is `tone`. Its first frame says what the encoder added.
pub const LAME_MP3: File = file(clip!("lame.mp3"), ("mp3", "mp3"), 2, CODED);
/// MP3 of 22.05 kHz by lame itself, one channel, frames of many lengths.
pub const VBR_MP3: File = file(clip!("vbr22.mp3"), ("mp3", "mp3"), 1, (22_050, 5513, 1000, 2500));
/// MP3 of 64 kbit/s, one channel, without tags and without a word on what the encoder added.
pub const PLAIN_MP3: File = file(clip!("plain.mp3"), ("mp3", "mp3"), 1, CODED);
/// AAC-LC, both channels, title `tone`; an edit list says what the encoder added.
pub const AAC_M4A: File = file(clip!("aac.m4a"), ("mp4", "aac"), 2, CODED);
/// Apple Lossless of 16 bits, both channels, title `tone`.
pub const ALAC_M4A: File = file(clip!("alac.m4a"), ("mp4", "alac"), 2, LOSSLESS);
/// Apple Lossless of 24 bits, one channel.
pub const ALAC24_M4A: File = file(clip!("alac24.m4a"), ("mp4", "alac"), 1, LOSSLESS);
/// A film: a red picture and two tracks of AAC-LC.
pub const FILM_MP4: File = file(clip!("film.mp4"), ("mp4", "aac"), 1, CODED);
/// Apple Lossless in a Core Audio file, one channel.
pub const ALAC_CAF: File = file(clip!("alac.caf"), ("caf", "alac"), 1, LOSSLESS);
/// Integers of 16 bits in a Core Audio file, both channels.
pub const TONE_CAF: File = file(clip!("tone.caf"), ("caf", "pcm_s16be"), 2, PLAIN);
/// Floats in a Core Audio file, both channels.
pub const TONE32_CAF: File = file(clip!("tone32.caf"), ("caf", "pcm_f32le"), 2, PLAIN);
/// AIFF of 16 bits, both channels.
pub const TONE_AIFF: File = file(clip!("tone.aiff"), ("aiff", "pcm_s16be"), 2, PLAIN);
/// AIFF of 24 bits, both channels.
pub const TONE24_AIFF: File = file(clip!("tone24.aiff"), ("aiff", "pcm_s24be"), 2, PLAIN);
/// AIFF-C whose lowest byte comes first, both channels.
pub const SOWT_AIFC: File = file(clip!("sowt.aifc"), ("aiff", "pcm_s16le"), 2, PLAIN);
/// AIFF-C of floats, both channels.
pub const TONE32_AIFC: File = file(clip!("tone32.aifc"), ("aiff", "pcm_f32be"), 2, PLAIN);
/// Sony Wave64 of 16 bits, both channels.
pub const TONE_W64: File = file(clip!("tone.w64"), ("w64", "pcm_s16le"), 2, PLAIN);
/// Sony Wave64 of µ-law, both channels.
pub const MULAW_W64: File = file(clip!("mulaw.w64"), ("w64", "pcm_mulaw"), 2, PLAIN);
/// RF64 of 24 bits, both channels, title `tone`; every length stands in its `ds64` chunk.
pub const TONE_RF64: File = file(clip!("tone.rf64"), ("rf64", "pcm_s24le"), 2, PLAIN);

/// WAV of 16 bits, both channels, title `tone`.
pub const TONE_WAV: File = file(clip!("tone.wav"), ("wave", "pcm_s16le"), 2, PLAIN);
/// WAV of 24 bits in the extensible format, both channels.
pub const TONE24_WAV: File = file(clip!("tone24.wav"), ("wave", "pcm_s24le"), 2, PLAIN);
/// WAV of floats, both channels.
pub const TONE32_WAV: File = file(clip!("tone32.wav"), ("wave", "pcm_f32le"), 2, PLAIN);
/// FLAC of 16 bits, both channels, title `tone`, in 8 frames.
pub const TONE_FLAC: File = file(clip!("tone.flac"), ("flac", "flac"), 2, LOSSLESS);
/// FLAC of 24 bits, one channel, in 8 frames.
pub const TONE24_FLAC: File = file(clip!("tone24.flac"), ("flac", "flac"), 1, LOSSLESS);

/// WAV and FLAC, the most common formats.
pub const COMMON: [File; 5] = [TONE_WAV, TONE24_WAV, TONE32_WAV, TONE_FLAC, TONE24_FLAC];

/// Every file of the less common formats that says how long it is.
pub const ALL: [File; 16] = [
    LAME_MP3,
    VBR_MP3,
    AAC_M4A,
    ALAC_M4A,
    ALAC24_M4A,
    FILM_MP4,
    ALAC_CAF,
    TONE_CAF,
    TONE32_CAF,
    TONE_AIFF,
    TONE24_AIFF,
    SOWT_AIFC,
    TONE32_AIFC,
    TONE_W64,
    MULAW_W64,
    TONE_RF64,
];

/// AC-3 in an MP4 file, which is not read.
pub const AC3_MP4: &[u8] = include_bytes!("../clips/files/ac3.mp4");
/// AAC-LC in an MP4 file that is written in fragments, which is not read.
pub const FRAGMENTS_MP4: &[u8] = include_bytes!("../clips/files/frag.mp4");

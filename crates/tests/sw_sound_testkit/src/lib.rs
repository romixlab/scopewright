//! Short sound clips written as WAV and FLAC files, for the tests of the code that opens and plays sound files (FILE-2)
//! and finds the bursts in them (TL-15).
//!
//! A test makes the clip it reads, so no recording is ever committed. The clips of [ogg] and
//! [files] are tones an encoder wrote. [asking] gives the bytes of any of them in pieces.

use std::io;
use std::path::Path;

pub mod asking;
pub mod files;
mod flac;
pub mod ogg;

/// A mono integer PCM clip: its rate and the width of a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    /// Samples a second.
    pub rate: u32,
    /// Bytes a sample: 1 to 8.
    pub bytes: u16,
}

impl Clip {
    /// Writes the sample `values` as a WAV file at `path`, each cut to the clip's width, little-endian.
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// The clip is wider than 8 bytes, or its data is over 4 GiB.
    pub fn wav(self, path: &Path, values: &[i64]) -> io::Result<()> {
        self.write(path, (1, values), &[])
    }

    /// Writes `values` as a WAV file of `channels` at `path`, the channels' samples interleaved as a WAV holds them.
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// As [`Self::wav`], or `channels` is 0.
    pub fn wav_channels(self, path: &Path, channels: u16, values: &[i64]) -> io::Result<()> {
        assert!(channels > 0, "a WAV holds at least one channel");
        self.write(path, (channels, values), &[])
    }

    /// Writes the sample `values` as a Broadcast WAV file at `path` whose `bext` chunk says it was made on `date`
    /// ("yyyy-mm-dd") at `time` ("hh:mm:ss"), UTC.
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// As [`Self::wav`], or `date` or `time` is longer than its field.
    pub fn bwf(self, path: &Path, values: &[i64], (date, time): (&str, &str)) -> io::Result<()> {
        assert!(date.len() <= 10, "a date is 10 bytes");
        assert!(time.len() <= 8, "a time is 8 bytes");
        let mut bext = vec![0u8; 320];
        bext.extend_from_slice(date.as_bytes());
        bext.resize(330, 0);
        bext.extend_from_slice(time.as_bytes());
        bext.resize(602, 0);
        let mut chunk = b"bext".to_vec();
        chunk.extend_from_slice(&u32::try_from(bext.len()).expect("a bext chunk is small").to_le_bytes());
        chunk.extend_from_slice(&bext);
        self.write(path, (1, values), &chunk)
    }

    /// Writes the sample `values` as a WAV file at `path` whose `LIST` `INFO` chunk says it was created at `made`, its
    /// `ICRD`: "yyyy-mm-dd", with a time or not (FILE-4).
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// As [`Self::wav`].
    pub fn wav_created(self, path: &Path, values: &[i64], made: &str) -> io::Result<()> {
        let mut text = made.as_bytes().to_vec();
        text.push(0);
        let len = |bytes: &[u8]| u32::try_from(bytes.len()).expect("a short tag").to_le_bytes();
        let mut info = b"INFOICRD".to_vec();
        info.extend_from_slice(&len(&text));
        info.extend_from_slice(&text);
        if text.len() % 2 == 1 {
            info.push(0);
        }
        let mut chunk = b"LIST".to_vec();
        chunk.extend_from_slice(&len(&info));
        chunk.extend_from_slice(&info);
        self.write(path, (1, values), &chunk)
    }

    /// Writes the sample `values` as a FLAC file at `path` as [`Self::flac`] does, with a `DATE` tag of `made`
    /// (FILE-4).
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// As [`Self::flac`].
    pub fn flac_dated(self, path: &Path, values: &[i64], made: &str) -> io::Result<()> {
        std::fs::write(path, flac::encode_tagged(self, values, Some(made)))
    }

    /// Writes the sample `values` as a FLAC file at `path`, each cut to the clip's width, its frames stored verbatim:
    /// valid FLAC, not compressed.
    ///
    /// # Errors
    ///
    /// The file could not be written.
    ///
    /// # Panics
    ///
    /// The clip is not 1, 2 or 3 bytes wide, its rate is past 20 bits, or it holds 2^36 samples or more.
    pub fn flac(self, path: &Path, values: &[i64]) -> io::Result<()> {
        std::fs::write(path, flac::encode_tagged(self, values, None))
    }

    fn write(self, path: &Path, (channels, values): (u16, &[i64]), extra: &[u8]) -> io::Result<()> {
        let width = usize::from(self.bytes);
        assert!((1..=8).contains(&width), "a sample is 1 to 8 bytes, not {width}");
        let mut data = Vec::with_capacity(values.len() * width);
        for s in values {
            data.extend_from_slice(s.to_le_bytes().get(..width).expect("the width is at most 8 bytes"));
        }
        std::fs::write(path, riff(Format { tag: PCM, channels, rate: self.rate, bytes: self.bytes }, &data, extra))
    }
}

/// Writes `values` as a mono WAV file of 32-bit floats at `path`, `rate` samples a second.
///
/// # Errors
///
/// The file could not be written.
///
/// # Panics
///
/// Its data is over 4 GiB.
pub fn float_wav(path: &Path, rate: u32, values: &[f32]) -> io::Result<()> {
    let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(path, riff(Format { tag: IEEE_FLOAT, channels: 1, rate, bytes: 4 }, &data, &[]))
}

/// The format tag of integer PCM.
const PCM: u16 = 1;
/// The format tag of IEEE floats.
const IEEE_FLOAT: u16 = 3;

/// The format of a WAV file's samples, as its `fmt ` chunk says.
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    /// Bytes a sample of one channel.
    bytes: u16,
}

/// A WAV file of `format` holding `data`, the chunks `extra` before it.
fn riff(format: Format, data: &[u8], extra: &[u8]) -> Vec<u8> {
    let Format { tag, channels, rate, bytes } = format;
    let len = u32::try_from(data.len()).expect("a test clip is far below 4 GiB");
    let mut out = Vec::with_capacity(44 + extra.len() + data.len());
    out.extend_from_slice(b"RIFF");
    let extra_len = u32::try_from(extra.len()).expect("extra chunks are small");
    out.extend_from_slice(&(36 + len + extra_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    let frame = bytes * channels;
    out.extend_from_slice(&(rate * u32::from(frame)).to_le_bytes());
    out.extend_from_slice(&frame.to_le_bytes());
    out.extend_from_slice(&(bytes * 8).to_le_bytes());
    out.extend_from_slice(extra);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// The values of a sawtooth over the full scale of `bits`, without end: a step of a large prime so neighbours differ.
pub fn saw(bits: u32) -> impl Iterator<Item = i64> {
    let span = 1i64 << bits;
    (0..).map(move |k: i64| (k * 7919 % span) - span / 2)
}

/// `len` values over the full scale of `bits`: a quiet noise with a click starting at each of `at`.
///
/// The noise is about 78 dB under full scale. A click of `click` samples is a tone at half the rate, half of
/// full scale high, that decays to the noise.
///
/// # Panics
///
/// `bits` is under 14 or over 62, or a click is longer than an `i64` counts.
pub fn clicks(bits: u32, len: usize, at: &[usize], click: usize) -> Vec<i64> {
    let half = 1i64 << (bits - 2);
    let noise = (1i64 << (bits - 1)) >> 13;
    let mut seed = 0x2545_f491_u64;
    let mut values: Vec<i64> = (0..len)
        .map(|_| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let spread = u64::try_from(2 * noise + 1).expect("the noise is positive");
            i64::try_from((seed >> 33) % spread).expect("under the noise") - noise
        })
        .collect();
    let width = i64::try_from(click).expect("a click is short");
    for start in at {
        for (k, value) in values.iter_mut().skip(*start).take(click).enumerate() {
            let k = i64::try_from(k).expect("a click is short");
            let sign = if k % 2 == 0 { 1 } else { -1 };
            *value += sign * half * (width - k) / width;
        }
    }
    values
}

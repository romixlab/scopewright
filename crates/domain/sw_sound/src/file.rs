//! A sound file open for reading, whatever its format: WAV and FLAC through `eventfull_symphonia`, Opus and Vorbis in
//! Ogg through `sw_ogg`.

use crate::SoundError;
use crate::widen::Blocks;
use core::fmt;
use eventfull_sound::{AudioInfo, SoundShape};
use eventfull_symphonia::{Encoding, FileDetails, FileSample, SymphoniaError};
use eventfull_time::{Tick, Ticks};
use std::io::{Read as _, SeekFrom};
use std::num::{NonZeroU16, NonZeroU32};
use sw_ogg::{Codec, Damage, OggError, OggFile};
use symphonia_core::io::MediaSource;

/// What an Ogg file begins with.
const OGG: [u8; 4] = *b"OggS";
/// What the files of the other reader begin with: WAV, WAV past 4 GiB, FLAC.
const OTHERS: [[u8; 4]; 3] = [*b"RIFF", *b"RF64", *b"fLaC"];
/// The extensions of Ogg sound files.
const OGG_EXTENSIONS: [&str; 3] = ["ogg", "oga", "opus"];

/// Why a sound file does not open or read, by its reader.
#[derive(Debug)]
#[non_exhaustive]
pub enum SoundFileError {
    /// A WAV or FLAC file, or one of no known format.
    Symphonia(SymphoniaError),
    /// An Ogg file.
    Ogg(OggError),
}

impl fmt::Display for SoundFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Symphonia(e) => e.fmt(f),
            Self::Ogg(e) => e.fmt(f),
        }
    }
}

impl core::error::Error for SoundFileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Symphonia(e) => e.source(),
            Self::Ogg(e) => e.source(),
        }
    }
}

impl From<SymphoniaError> for SoundFileError {
    fn from(e: SymphoniaError) -> Self {
        Self::Symphonia(e)
    }
}

impl From<OggError> for SoundFileError {
    fn from(e: OggError) -> Self {
        Self::Ogg(e)
    }
}

/// A sound file open for reading: WAV (PCM integers and floats), FLAC, or Opus or Vorbis in Ogg.
#[derive(Debug)]
pub struct SoundFile(Format);

/// The reader of a file.
#[derive(Debug)]
enum Format {
    Symphonia(Box<eventfull_symphonia::SoundFile>),
    Ogg(Box<Ogg>),
}

impl SoundFile {
    /// Opens the sound file at `path`; its extension helps tell the format.
    ///
    /// # Errors
    ///
    /// [SoundError::File] for a file that does not open or holds no sound that is read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path(path: &std::path::Path) -> Result<Self, SoundError> {
        let file = std::fs::File::open(path).map_err(SymphoniaError::Open)?;
        Self::open(Box::new(file), path.extension().and_then(|e| e.to_str()))
    }

    /// Opens the sound in `source`, which stands at its start: its format is told from its first bytes, and from the file
    /// name's `extension` where they say nothing.
    ///
    /// # Errors
    ///
    /// [SoundError::File] for a source that does not read or holds no sound that is read.
    pub fn open(mut source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<Self, SoundError> {
        let format = if is_ogg(source.as_mut(), extension).map_err(SymphoniaError::Open)? {
            Format::Ogg(Box::new(Ogg::open(source)?))
        } else {
            Format::Symphonia(Box::new(eventfull_symphonia::SoundFile::open(source, extension)?))
        };
        Ok(Self(format))
    }

    /// Its rate, channels and length.
    pub fn info(&self) -> &AudioInfo {
        match &self.0 {
            Format::Symphonia(file) => file.info(),
            Format::Ogg(file) => &file.info,
        }
    }

    /// How it stores its samples; those of Opus and Vorbis decode to floats.
    pub fn encoding(&self) -> Encoding {
        match &self.0 {
            Format::Symphonia(file) => file.encoding(),
            Format::Ogg(_) => Encoding::Float32,
        }
    }

    /// Its container, codec and tags.
    pub fn details(&self) -> &FileDetails {
        match &self.0 {
            Format::Symphonia(file) => file.details(),
            Format::Ogg(file) => &file.details,
        }
    }

    /// What of the file is missing in what was read so far, in a few words that go on "read, but": at most 54 bytes. None
    /// for a whole file, and for WAV and FLAC, whose reader does not say it.
    pub fn missing(&self) -> Option<String> {
        match &self.0 {
            Format::Symphonia(_) => None,
            Format::Ogg(file) => missing_text(file.file.damage()),
        }
    }

    /// Goes back to the first sample.
    pub(crate) fn rewind(&mut self) -> Result<(), SoundError> {
        match &mut self.0 {
            Format::Symphonia(file) => file.rewind()?,
            Format::Ogg(file) => file.file.rewind()?,
        }
        Ok(())
    }
}

impl<T: FileSample + OfFloat> Blocks<T> for SoundFile {
    fn next_block(&mut self, out: &mut Vec<T>) -> Result<Option<u64>, SoundError> {
        match &mut self.0 {
            Format::Symphonia(file) => Ok(file.next_block(out)?),
            Format::Ogg(file) => {
                let first = file.file.next_block(&mut file.block)?;
                out.clear();
                out.extend(file.block.iter().map(|value| T::of_float(*value)));
                Ok(first.map(|first| first.get()))
            }
        }
    }
}

/// Whether `source` is an Ogg file: by its first bytes, or by its `extension` where they are of no other format, so a
/// damaged first page still goes to the reader that passes it. Leaves `source` at its start.
fn is_ogg(source: &mut dyn MediaSource, extension: Option<&str>) -> std::io::Result<bool> {
    let mut magic = Vec::with_capacity(OGG.len());
    std::io::Read::take(&mut *source, OGG.len() as u64).read_to_end(&mut magic)?;
    source.seek(SeekFrom::Start(0))?;
    let is_named = extension.is_some_and(|extension| OGG_EXTENSIONS.iter().any(|ogg| extension.eq_ignore_ascii_case(ogg)));
    Ok(magic == OGG || is_named && !OTHERS.iter().any(|other| magic == *other))
}

/// What `damage` left out, in a few words: the first two things of it, so a job's phase holds them.
fn missing_text(damage: Damage) -> Option<String> {
    let parts = [
        (damage.has_holes(), "damaged parts are left out"),
        (damage.is_cut, "its end may be missing"),
        (damage.has_more, "it holds more sounds"),
    ];
    let said: Vec<_> = parts.iter().filter(|(is_so, _)| *is_so).map(|(_, part)| *part).take(2).collect();
    (!said.is_empty()).then(|| said.join(" and "))
}

/// An Ogg file with what the app asks of a sound file.
#[derive(Debug)]
struct Ogg {
    file: OggFile<Box<dyn MediaSource>>,
    info: AudioInfo,
    details: FileDetails,
    /// The samples of the last block.
    block: Vec<f32>,
}

impl Ogg {
    fn open(source: Box<dyn MediaSource>) -> Result<Self, SoundError> {
        let file = OggFile::open(source)?;
        let head = file.head();
        // the reader refuses a file without a rate or channels
        let shape = SoundShape {
            rate: NonZeroU32::new(head.rate.get()).unwrap_or(NonZeroU32::MIN),
            channels: NonZeroU16::new(u16::from(head.channels.get())).unwrap_or(NonZeroU16::MIN),
        };
        let samples = head.samples.and_then(|samples| i64::try_from(samples.get()).ok());
        let length = samples.and_then(|samples| shape.tick_of(Tick(0), samples));
        let info = AudioInfo {
            rate: shape.rate,
            channels: shape.channels,
            length: length.map(|end| Ticks(end.0)),
        };
        let details = FileDetails {
            container: "ogg",
            codec: match head.codec {
                Codec::Opus => "opus",
                Codec::Vorbis => "vorbis",
            },
            bits: None,
            tags: head.tags.clone(),
        };
        Ok(Self { file, info, details, block: Vec::new() })
    }
}

/// A sample made of a float whose full scale is 1.
pub(crate) trait OfFloat {
    /// The sample nearest to `value`, at most full scale.
    fn of_float(value: f32) -> Self;
}

impl OfFloat for f32 {
    fn of_float(value: f32) -> Self {
        value
    }
}

impl OfFloat for i16 {
    fn of_float(value: f32) -> Self {
        // the cast keeps to full scale
        (value * 32_768.0).round() as Self
    }
}

impl OfFloat for i32 {
    fn of_float(value: f32) -> Self {
        // the cast keeps to full scale
        (f64::from(value) * 2_147_483_648.0).round() as Self
    }
}

#[cfg(test)]
mod tests {
    use super::{OfFloat as _, is_ogg, missing_text};
    use std::io::Cursor;
    use sw_ogg::Damage;

    #[test]
    fn a_file_is_ogg_by_its_first_bytes_then_by_its_name() {
        let is = |bytes: &'static [u8], extension| is_ogg(&mut Cursor::new(bytes), extension).expect("bytes read");
        assert!(is(b"OggS and more", None));
        assert!(is(b"OggS and more", Some("wav")), "the bytes win");
        assert!(!is(b"RIFF and more", Some("ogg")), "the bytes win");
        assert!(is(b"damaged", Some("OPUS")));
        assert!(!is(b"", Some("wav")));
    }

    #[test]
    fn what_is_missing_fits_a_jobs_phase() {
        let mut damage = Damage::default();
        assert_eq!(missing_text(damage), None);
        damage.has_more = true;
        assert_eq!(missing_text(damage).as_deref(), Some("it holds more sounds"));
        damage.is_cut = true;
        damage.losses = ww_si::Count::new(3);
        let text = missing_text(damage).expect("damaged");
        assert_eq!(text, "damaged parts are left out and its end may be missing");
        assert!(text.len() <= 54, "a phase takes 64 bytes, and `read, but ` 10 of them");
    }

    #[test]
    fn a_float_becomes_an_integer_of_the_same_scale() {
        assert_eq!((i16::of_float(-1.0), i16::of_float(1.0), i16::of_float(0.5)), (i16::MIN, i16::MAX, 16_384));
        assert_eq!((i32::of_float(-1.0), i32::of_float(0.5)), (i32::MIN, 1 << 30));
    }
}

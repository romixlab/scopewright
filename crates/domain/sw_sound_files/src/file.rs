//! A sound file open for reading, whatever its format, and the choice of its reader.

use crate::coded::Coded;
use crate::error::SoundFileError;
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, field, known};
use crate::meter::{Meter, Metered};
use crate::pcm::{Pcm, RawLayout};
use crate::sample::SampleValue;
use crate::wave::{W64_ID, Wide};
use crate::{aiff, caf, id3, mp4, mpeg, wave};
use core::fmt;
use eventfull_sound::{SoundShape, TICKS_PER_SECOND};
use eventfull_symphonia::{Encoding, SymphoniaError};
use eventfull_time::Ticks;
use exact_units::units::Sample;
use exact_units::{Bytes, Count, Index};
use std::io::ErrorKind;
use std::num::{NonZeroU16, NonZeroU32};
use sw_ogg::{Codec, OggFile};
use symphonia_core::errors::Error;
use symphonia_core::io::MediaSource;

/// Most bytes that tell a format.
const MAGIC_LEN: u32 = 16;
/// What the files of `eventfull_symphonia` begin with: WAV and FLAC.
const OTHERS: [[u8; 4]; 2] = [*b"RIFF", *b"fLaC"];
/// What the files of one format begin with.
const MAGICS: [([u8; 4], Format); 6] = [
    (*b"OggS", Format::Ogg),
    (*b"RIFF", Format::Symphonia),
    (*b"fLaC", Format::Symphonia),
    (*b"RF64", Format::Own(Own::Wide(Wide::Rf64))),
    (*b"BW64", Format::Own(Own::Wide(Wide::Rf64))),
    (*b"caff", Format::Own(Own::Caf)),
];
/// The kinds of `FORM` that are AIFF.
const AIFF_KINDS: [[u8; 4]; 2] = [*b"AIFF", *b"AIFC"];
/// The boxes an MP4 file may begin with.
const MP4_NAMES: [[u8; 4]; 6] = [*b"ftyp", *b"moov", *b"mdat", *b"free", *b"skip", *b"wide"];
/// Most blocks in a row that do not decode: a FLAC or WAV file with more of them ends there.
const LOSSES_IN_A_ROW_MAX: u32 = 64;

/// The extensions of the sound files that open, in lower case, the usual one of a format first.
pub const EXTENSIONS: [&str; 14] = [
    "wav", "flac", "ogg", "oga", "opus", "mp3", "m4a", "mp4", "aif", "aiff", "aifc", "caf", "w64", "rf64",
];

/// A sound file open for reading.
pub struct SoundFile {
    head: Head,
    reader: Reader,
    /// What was left out so far.
    damage: Damage,
    /// What of it was known when the file opened.
    first_damage: Damage,
}

/// The reader of a file.
enum Reader {
    /// One of this crate, and the bytes it reads.
    Own(Input, Body),
    /// WAV and FLAC.
    Symphonia(Box<Symphonia>),
    /// Opus and Vorbis.
    Ogg(Box<Ogg>),
}

/// A sound a reader of this crate opened.
pub(crate) struct Opened {
    pub(crate) head: Head,
    pub(crate) body: Body,
    pub(crate) damage: Damage,
}

/// What gives the samples of a file, apart from its bytes.
pub(crate) enum Body {
    Pcm(Pcm),
    Coded(Box<Coded>),
}

impl From<Pcm> for Body {
    fn from(pcm: Pcm) -> Self {
        Self::Pcm(pcm)
    }
}

impl From<Coded> for Body {
    fn from(coded: Coded) -> Self {
        Self::Coded(Box::new(coded))
    }
}

impl fmt::Debug for SoundFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundFile")
            .field("head", &self.head)
            .field("damage", &self.damage)
            .finish_non_exhaustive()
    }
}

/// The formats, by the reader each has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// WAV, FLAC, and whatever is unknown: its reader says so.
    Symphonia,
    Ogg,
    Own(Own),
}

/// The formats this crate itself reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Own {
    Wide(Wide),
    Aiff,
    Caf,
    Mp4,
    Mp3,
}

impl Own {
    /// Opens the sound in `input`, a file of this format.
    fn open(self, input: &mut Input) -> Result<Opened, SoundFileError> {
        match self {
            Self::Wide(wide) => wave::open(input, wide),
            Self::Aiff => aiff::open(input),
            Self::Caf => caf::open(input),
            Self::Mp4 => mp4::open(input),
            Self::Mp3 => mpeg::open(input),
        }
    }
}

impl SoundFile {
    /// Opens the sound in `source`: its format is told from its first bytes, and from the file name's `extension` where
    /// they say nothing.
    ///
    /// # Errors
    ///
    /// [SoundFileError] for a source that does not read or holds no sound that is read.
    pub fn open(source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<Self, SoundFileError> {
        let mut input = Input::new(source)?;
        let opened = match format_of(&mut input, extension)? {
            Format::Symphonia => return Symphonia::open(input.into_source()?, extension),
            Format::Ogg => return Ogg::open(input.into_source()?),
            Format::Own(own) => own.open(&mut input)?,
        };
        Ok(Self::new(opened.head, Reader::Own(input, opened.body), opened.damage))
    }

    /// Opens `source` as nothing but samples laid out as `layout`, whatever it holds. Bytes after the last whole sample are
    /// left out.
    ///
    /// # Errors
    ///
    /// [SoundFileError::Read] for a source that does not seek, [SoundFileError::Header] for more channels than are read.
    pub fn open_raw(source: Box<dyn MediaSource>, layout: RawLayout) -> Result<Self, SoundFileError> {
        let input = Input::new(source)?;
        let (pcm, damage) = Pcm::new("raw", layout, &input, (Bytes::new(0), input.len()))?;
        let head = Head {
            container: "raw",
            codec: layout.number.name(layout.order),
            bits: Some(layout.bits()),
            encoding: layout.number.encoding(),
            shape: layout.shape,
            samples: Some(pcm.samples()),
            ends: Ends::Whole,
            tags: Vec::new(),
        };
        Ok(Self::new(head, Reader::Own(input, pcm.into()), damage))
    }

    const fn new(head: Head, reader: Reader, damage: Damage) -> Self {
        Self { head, reader, damage, first_damage: damage }
    }

    /// What it says of its sound.
    pub const fn head(&self) -> &Head {
        &self.head
    }

    /// About how many samples it holds, for a limit on memory: what its head says, or what the first frame of an MP3 file and
    /// the file's length come to. None where neither is known.
    pub fn samples_about(&self) -> Option<Count<Sample, u64>> {
        self.head.samples.or_else(|| match &self.reader {
            Reader::Own(input, Body::Coded(coded)) => Some(coded.about(input.len())),
            _ => None,
        })
    }

    /// What of it was left out so far: all of it once [Self::next_block] answered none.
    pub const fn damage(&self) -> Damage {
        self.damage
    }

    /// What of it is missing in what was read so far, in a few words that go on "read, but": at most 54 bytes. None for a
    /// whole file.
    pub fn missing(&self) -> Option<String> {
        self.damage.text(self.head.ends)
    }

    /// Goes back to the first sample.
    ///
    /// # Errors
    ///
    /// [SoundFileError] for a source that does not seek.
    pub fn rewind(&mut self) -> Result<(), SoundFileError> {
        match &mut self.reader {
            Reader::Own(_, Body::Pcm(pcm)) => pcm.seek(Index::new(0)),
            Reader::Own(_, Body::Coded(coded)) => coded.rewind(),
            Reader::Symphonia(file) => file.rewind()?,
            Reader::Ogg(file) => file.rewind()?,
        }
        self.damage = self.first_damage;
        Ok(())
    }

    /// Goes to the sample `to`, so the next block begins with it: false, and nothing changes, where the file ends before,
    /// or its format does not say where its sound is, as MP3, WAV, FLAC and Ogg here do not.
    pub fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        if self.head.samples.is_none_or(|samples| to.get() > samples.get()) {
            return false;
        }
        match &mut self.reader {
            Reader::Own(_, Body::Pcm(pcm)) => {
                pcm.seek(to);
                true
            }
            Reader::Own(_, Body::Coded(coded)) => coded.seek(to),
            Reader::Symphonia(_) | Reader::Ogg(_) => false,
        }
    }

    /// Replaces `out` with the next samples, the channels of each interleaved: the index of the first, or none at the end.
    ///
    /// A step reads and decodes a limited amount, so a block may be empty: there is more. An index past the end of the last
    /// block is a hole in the file, and silence belongs there.
    ///
    /// # Errors
    ///
    /// [SoundFileError::Read], or the reader's own, when the source does not read; the readers of this crate then go on
    /// where they were. Damage is no error: [Self::damage] tells it.
    pub fn next_block<T: SampleValue>(&mut self, out: &mut Vec<T>) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        match &mut self.reader {
            Reader::Own(input, Body::Pcm(pcm)) => Ok(pcm.next_block(input, &mut self.damage, out)?),
            Reader::Own(input, Body::Coded(coded)) => coded.next_block(input, &mut self.damage, out),
            Reader::Symphonia(file) => file.next_block(&self.head, &mut self.damage, out),
            Reader::Ogg(file) => file.next_block(&mut self.damage, out),
        }
    }
}

/// The format of `input`: by its first bytes, or by its `extension` where they are of none, so a damaged start still goes
/// to a reader that passes it.
fn format_of(input: &mut Input, extension: Option<&str>) -> Result<Format, SoundFileError> {
    let mut magic = Vec::new();
    input.read(Bytes::new(0), Bytes::new(MAGIC_LEN), &mut magic)?;
    if let Some(tag) = id3::tag_len(&magic) {
        // some programs put the tags of MP3 before other sound
        let after = input.array::<4>(tag)?;
        return Ok(if after.is_some_and(|after| OTHERS.contains(&after)) {
            Format::Symphonia
        } else {
            Format::Own(Own::Mp3)
        });
    }
    Ok(format_by_magic(&magic).unwrap_or_else(|| format_by_name(&magic, extension)))
}

/// The format of a file that begins with `magic`; none for bytes of none.
fn format_by_magic(magic: &[u8]) -> Option<Format> {
    let id = field::<4>(magic, 0)?;
    if let Some(format) = known(id, &MAGICS) {
        return Some(format);
    }
    if id == *b"FORM" {
        let is_read = field(magic, 8).is_some_and(|kind| AIFF_KINDS.contains(&kind));
        return is_read.then_some(Format::Own(Own::Aiff));
    }
    if magic == W64_ID {
        return Some(Format::Own(Own::Wide(Wide::W64)));
    }
    let is_mp4 = field(magic, 4).is_some_and(|name| MP4_NAMES.contains(&name));
    is_mp4.then_some(Format::Own(Own::Mp4))
}

/// The format of a file by its `extension`, where its first bytes, `magic`, are of none.
fn format_by_name(magic: &[u8], extension: Option<&str>) -> Format {
    let is_named = |names: &[&str]| extension.is_some_and(|own| names.iter().any(|name| own.eq_ignore_ascii_case(name)));
    if is_named(&["ogg", "oga", "opus"]) {
        return Format::Ogg;
    }
    if is_named(&["mp3"]) || mpeg::is_frame(magic) {
        return Format::Own(Own::Mp3);
    }
    Format::Symphonia
}

/// The samples of `shape` a file of `length` holds.
fn samples_of(shape: SoundShape, length: Ticks) -> Option<Count<Sample, u64>> {
    let length = u128::try_from(length.0).ok()?;
    let whole = (length * u128::from(shape.rate.get())).div_ceil(u128::try_from(TICKS_PER_SECOND).ok()?);
    u64::try_from(whole).ok().map(Count::new)
}

/// A WAV or FLAC file.
struct Symphonia {
    file: eventfull_symphonia::SoundFile,
    meter: Meter,
    /// The sample after the last one given.
    reached: Index<Sample, u64>,
}

impl Symphonia {
    fn open(source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<SoundFile, SoundFileError> {
        let (source, meter) = Metered::new(source);
        let file = eventfull_symphonia::SoundFile::open(Box::new(source), extension)?;
        let (info, details) = (file.info(), file.details());
        let shape = info.shape();
        let samples = info.length.and_then(|length| samples_of(shape, length));
        let head = Head {
            container: details.container,
            codec: details.codec,
            bits: details.bits.map(Count::new),
            encoding: file.encoding(),
            shape,
            samples,
            ends: Ends::Whole,
            tags: details.tags.clone(),
        };
        let reader = Reader::Symphonia(Box::new(Self { file, meter, reached: Index::new(0) }));
        Ok(SoundFile::new(head, reader, Damage::default()))
    }

    fn rewind(&mut self) -> Result<(), SoundFileError> {
        self.meter.begin();
        self.file.rewind()?;
        self.reached = Index::new(0);
        Ok(())
    }

    /// The next block, as [SoundFile::next_block] gives it. A block that does not decode is a hole.
    fn next_block<T: SampleValue>(
        &mut self,
        head: &Head,
        damage: &mut Damage,
        out: &mut Vec<T>,
    ) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        self.meter.begin();
        let losses = damage.losses;
        for _ in 0..LOSSES_IN_A_ROW_MAX {
            match self.file.next_block(out) {
                Ok(Some(first)) => {
                    // the reader passes damaged frames without a word: they show in the place of the next one
                    if first > self.reached.get() && damage.losses == losses {
                        damage.lose();
                    }
                    let samples = out.len() / usize::from(head.shape.channels.get());
                    self.reached = Index::new(first.saturating_add(samples as u64));
                    return Ok(Some(Index::new(first)));
                }
                Ok(None) => return Ok(self.end(head, damage, out)),
                Err(SymphoniaError::Decode(Error::DecodeError(_))) => damage.lose(),
                Err(SymphoniaError::Decode(Error::IoError(e))) if e.kind() == ErrorKind::UnexpectedEof => {
                    return Ok(self.end(head, damage, out));
                }
                Err(_) if self.meter.is_spent() => break,
                Err(e) => return Err(e.into()),
            }
        }
        out.clear();
        damage.is_cut = true;
        Ok(None)
    }

    /// The end of the file, which is a cut one where it promised more. One written into a pipe promises nothing.
    fn end<T>(&self, head: &Head, damage: &mut Damage, out: &mut Vec<T>) -> Option<Index<Sample, u64>> {
        out.clear();
        damage.is_cut |= head.samples.is_some_and(|samples| self.reached.get() < samples.get());
        None
    }
}

/// An Ogg file.
struct Ogg {
    file: OggFile<Metered>,
    meter: Meter,
    /// The samples of the last block.
    block: Vec<f32>,
}

impl Ogg {
    fn open(source: Box<dyn MediaSource>) -> Result<SoundFile, SoundFileError> {
        let (source, meter) = Metered::new(source);
        let file = OggFile::open(source)?;
        let own = file.head();
        // the reader refuses a file without a rate or channels
        let shape = SoundShape {
            rate: NonZeroU32::new(own.rate.get()).unwrap_or(NonZeroU32::MIN),
            channels: NonZeroU16::new(u16::from(own.channels.get())).unwrap_or(NonZeroU16::MIN),
        };
        let codec = match own.codec {
            Codec::Opus => "opus",
            Codec::Vorbis => "vorbis",
        };
        let head = Head {
            container: "ogg",
            codec,
            bits: None,
            encoding: Encoding::Float32,
            shape,
            samples: own.samples,
            // its positions count the file's own samples only
            ends: Ends::Cut,
            tags: own.tags.clone(),
        };
        let damage = file.damage().into();
        Ok(SoundFile::new(head, Reader::Ogg(Box::new(Self { file, meter, block: Vec::new() })), damage))
    }

    fn rewind(&mut self) -> Result<(), SoundFileError> {
        self.meter.begin();
        Ok(self.file.rewind()?)
    }

    /// The next block, as [SoundFile::next_block] gives it.
    fn next_block<T: SampleValue>(&mut self, damage: &mut Damage, out: &mut Vec<T>) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        out.clear();
        self.meter.begin();
        let first = match self.file.next_block(&mut self.block) {
            Ok(first) => first,
            // no page of its sound in the longest stretch a step reads
            Err(_) if self.meter.is_spent() => {
                damage.is_cut = true;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        *damage = self.file.damage().into();
        out.extend(self.block.iter().map(|value| T::of_float(*value)));
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::{EXTENSIONS, Format, Own, format_of};
    use crate::input::Input;
    use crate::wave::Wide;
    use std::io::Cursor;

    #[test]
    fn a_file_is_known_by_its_first_bytes_then_by_its_name() {
        let is = |bytes: &'static [u8], extension| {
            let mut input = Input::new(Box::new(Cursor::new(bytes))).expect("opens");
            format_of(&mut input, extension).expect("bytes read")
        };
        assert_eq!(is(b"OggS and more", None), Format::Ogg);
        assert_eq!(is(b"OggS and more", Some("wav")), Format::Ogg, "the bytes win");
        assert_eq!(is(b"RIFF and more", Some("ogg")), Format::Symphonia, "the bytes win");
        assert_eq!(is(b"damaged", Some("OPUS")), Format::Ogg);
        assert_eq!(is(b"damaged", Some("MP3")), Format::Own(Own::Mp3));
        assert_eq!(is(b"", Some("wav")), Format::Symphonia);
        assert_eq!(is(b"BW64\xff\xff\xff\xffWAVE", None), Format::Own(Own::Wide(Wide::Rf64)));
        assert_eq!(is(b"FORM\0\0\0\x04AIFC", None), Format::Own(Own::Aiff));
        assert_eq!(is(b"FORM\0\0\0\x048SVX", None), Format::Symphonia, "no sound that is read");
        assert_eq!(is(b"\0\0\0\x18ftypM4A ", None), Format::Own(Own::Mp4));
        assert_eq!(is(b"\xff\xfb\x90\x64", None), Format::Own(Own::Mp3));
        assert_eq!(is(b"ID3\x04\0\0\0\0\0\x01xfLaC", None), Format::Symphonia);
        assert_eq!(is(b"ID3\x04\0\0\0\0\0\x01x\xff\xfb\x90\x64", None), Format::Own(Own::Mp3));
    }

    #[test]
    fn extensions_are_in_lower_case_and_named_once() {
        for (at, extension) in EXTENSIONS.iter().enumerate() {
            assert_eq!(**extension, extension.to_ascii_lowercase());
            assert_eq!(EXTENSIONS.iter().position(|other| other == extension), Some(at));
        }
    }
}

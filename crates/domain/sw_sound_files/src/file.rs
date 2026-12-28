//! A sound file open for reading, whatever its format, and one on its way open.

use crate::coded::Coded;
use crate::error::SoundFileError;
use crate::format::{Format, format_of};
use crate::head::{Damage, Encoding, Ends, Head};
use crate::id3;
use crate::input::Input;
use crate::meter::{Meter, Metered};
use crate::pcm::{Pcm, RawLayout};
use crate::sample::SampleValue;
use crate::tags::Tags;
use core::fmt;
use eventfull_sound::SoundShape;
use exact_units::units::Sample;
use exact_units::{Bytes, Count, Index};
use std::io;
use std::num::{NonZeroU16, NonZeroU32};
use sw_ogg::{Codec, OggError, OggFile};
use symphonia_core::io::MediaSource;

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

/// A sound file on its way open, for a source whose bytes arrive in pieces.
///
/// Such a source answers a read it has no bytes for with an error of kind [WouldBlock](io::ErrorKind::WouldBlock), and never
/// says that its bytes end there. [Self::step] then fails with [SoundFileError::Wanted], which names the bytes. Called again
/// it goes on: what was read is kept, so the source may forget what it gave. [SoundFile::next_block] works the same way.
///
/// ```
/// use std::io::Cursor;
/// use sw_sound_files::{Opening, SoundFileError};
///
/// let mut opening = Opening::new(Box::new(Cursor::new(b"no sound")), None)?;
/// match opening.step() {
///     Ok(file) => assert!(file.head().samples.is_some()),
///     Err(SoundFileError::Wanted { at, len }) => assert!(at.get() < 8 && len.get() > 0, "get these, then step again"),
///     Err(error) => assert_eq!(error.to_string(), "the file is of no format that is read"),
/// }
/// # Ok::<(), SoundFileError>(())
/// ```
pub struct Opening {
    state: State,
    extension: Option<String>,
}

/// How far the opening of a file is.
enum State {
    /// Its format is unknown yet, or one of this crate.
    Own(Input),
    Ogg(Box<sw_ogg::Opening<Metered>>, Meter),
    /// The file was given, or its source is lost.
    Over,
}

impl fmt::Debug for Opening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opening").field("extension", &self.extension).finish_non_exhaustive()
    }
}

impl Opening {
    /// Begins to open the sound in `source`: its format is told from its first bytes, and from the file name's `extension`
    /// where they say nothing. Nothing is read yet.
    ///
    /// # Errors
    ///
    /// [SoundFileError::Read] for a source that does not seek.
    pub fn new(source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<Self, SoundFileError> {
        Ok(Self {
            state: State::Own(Input::new(source)?),
            extension: extension.map(str::to_owned),
        })
    }

    /// Opens the file, from where the last call stopped.
    ///
    /// # Errors
    ///
    /// [SoundFileError::Wanted] for bytes that are not here yet: call it again once they are. Any other error is final: the
    /// source does not read or holds no sound that is read, or the file was given before.
    pub fn step(&mut self) -> Result<SoundFile, SoundFileError> {
        let opened = match &mut self.state {
            State::Own(input) => open_own(input, self.extension.as_deref())?,
            State::Ogg(..) | State::Over => None,
        };
        match (core::mem::replace(&mut self.state, State::Over), opened) {
            (State::Own(input), Some(opened)) => Ok(SoundFile::new(opened.head, Reader::Own(input, opened.body), opened.damage)),
            (State::Own(input), None) => {
                let (source, meter) = Metered::new(input.into_source()?);
                self.step_ogg(Box::new(sw_ogg::Opening::new(source)), meter)
            }
            (State::Ogg(opening, meter), _) => self.step_ogg(opening, meter),
            (State::Over, _) => Err(SoundFileError::Read(io::Error::other("it was opened before"))),
        }
    }

    /// Goes on with `opening`, whose source `meter` measures, and keeps it where bytes are wanted.
    fn step_ogg(&mut self, mut opening: Box<sw_ogg::Opening<Metered>>, meter: Meter) -> Result<SoundFile, SoundFileError> {
        match opening.step() {
            Ok(file) => Ok(Ogg::opened(file, meter)),
            Err(error) => {
                self.state = State::Ogg(opening, meter);
                Err(error.into())
            }
        }
    }
}

/// Opens the sound in `input` with a reader of this crate; none for an Ogg file, which has another. Called again after an
/// error it reads the same.
fn open_own(input: &mut Input, extension: Option<&str>) -> Result<Option<Opened>, SoundFileError> {
    input.restart();
    let (own, at) = match format_of(input, extension)?.ok_or(SoundFileError::Unknown)? {
        (Format::Ogg, _) => return Ok(None),
        (Format::Own(own), at) => (own, at),
    };
    let mut opened = own.open(input, at)?;
    if at.get() > 0 && opened.head.tags.is_empty() {
        // the tags of MP3 before a file that has none of its own
        let mut tags = Tags::default();
        id3::read(input, &mut tags)?;
        opened.head.tags = tags.into_list();
    }
    input.forget();
    Ok(Some(opened))
}

impl SoundFile {
    /// Opens the sound in `source`, which has all its bytes; [Opening] is for one that has not. Its format is told from its
    /// first bytes, and from the file name's `extension` where they say nothing.
    ///
    /// # Errors
    ///
    /// [SoundFileError] for a source that does not read or holds no sound that is read.
    pub fn open(source: Box<dyn MediaSource>, extension: Option<&str>) -> Result<Self, SoundFileError> {
        Opening::new(source, extension)?.step()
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
            Reader::Own(input, Body::Coded(coded)) => coded.about(input.len()),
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
            Reader::Own(_, Body::Pcm(pcm)) => pcm.rewind(),
            Reader::Own(_, Body::Coded(coded)) => coded.rewind(),
            Reader::Ogg(file) => file.rewind()?,
        }
        self.damage = self.first_damage;
        Ok(())
    }

    /// Goes to the sample `to`, so the next block begins with it: false, and nothing changes, where the file ends before,
    /// or its format does not say where its sound is, as MP3, FLAC and Ogg here do not. Nothing is read.
    pub fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        if self.head.samples.is_none_or(|samples| to.get() > samples.get()) {
            return false;
        }
        match &mut self.reader {
            Reader::Own(_, Body::Pcm(pcm)) => pcm.seek(to),
            Reader::Own(_, Body::Coded(coded)) => coded.seek(to),
            Reader::Ogg(_) => false,
        }
    }

    /// Replaces `out` with the next samples, the channels of each interleaved: the index of the first, or none at the end.
    ///
    /// A step reads and decodes a limited amount, so a block may be empty: there is more. An index past the end of the last
    /// block is a hole in the file, and silence belongs there.
    ///
    /// # Errors
    ///
    /// [SoundFileError::Wanted] for bytes that are not here yet: the same call goes on once they are, and no sample is lost.
    /// [SoundFileError::Read], or the reader's own, when the source does not read; the readers of this crate then go on
    /// where they were. Damage is no error: [Self::damage] tells it.
    pub fn next_block<T: SampleValue>(&mut self, out: &mut Vec<T>) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        match &mut self.reader {
            Reader::Own(input, Body::Pcm(pcm)) => Ok(pcm.next_block(input, &mut self.damage, out)?),
            Reader::Own(input, Body::Coded(coded)) => coded.next_block(input, &mut self.damage, out),
            Reader::Ogg(file) => file.next_block(&mut self.damage, out),
        }
    }
}

/// An Ogg file.
struct Ogg {
    file: OggFile<Metered>,
    meter: Meter,
    /// The last step stopped for bytes that were not here, and the next one goes on with it.
    is_begun: bool,
    /// The samples of the last block.
    block: Vec<f32>,
}

impl Ogg {
    /// The sound of `file`, whose source `meter` measures.
    fn opened(file: OggFile<Metered>, meter: Meter) -> SoundFile {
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
        let reader = Self { file, meter, is_begun: false, block: Vec::new() };
        SoundFile::new(head, Reader::Ogg(Box::new(reader)), damage)
    }

    fn rewind(&mut self) -> Result<(), SoundFileError> {
        self.is_begun = false;
        self.meter.begin();
        Ok(self.file.rewind()?)
    }

    /// The next block, as [SoundFile::next_block] gives it.
    fn next_block<T: SampleValue>(&mut self, damage: &mut Damage, out: &mut Vec<T>) -> Result<Option<Index<Sample, u64>>, SoundFileError> {
        out.clear();
        if !core::mem::take(&mut self.is_begun) {
            self.meter.begin();
        }
        let first = match self.file.next_block(&mut self.block) {
            Ok(first) => first,
            Err(e @ OggError::Wanted { .. }) => {
                self.is_begun = true;
                return Err(e.into());
            }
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
    use super::EXTENSIONS;

    #[test]
    fn extensions_are_in_lower_case_and_named_once() {
        for (at, extension) in EXTENSIONS.iter().enumerate() {
            assert_eq!(**extension, extension.to_ascii_lowercase());
            assert_eq!(EXTENSIONS.iter().position(|other| other == extension), Some(at));
        }
    }
}

//! An Ogg file open for reading: its head, then its samples page by page.

use crate::decode::Decoder;
use crate::head::{Channels, Codec};
use crate::headers::{Headers, Reading};
use crate::packets::Packets;
use crate::page::{Page, Pages};
use crate::place::Place;
use crate::{Damage, OggError};
use core::fmt;
use exact_units::units::Sample;
use exact_units::{Bytes, Count, Hz, Index};
use std::io::{Read, Seek};

/// Most samples a byte of a file stands for: an Opus packet of one byte lasts up to 120 ms.
const SAMPLES_PER_BYTE_MAX: Count<Sample, u64> = Count::new(5760);

/// What the headers of a file say of its sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// Its codec.
    pub codec: Codec,
    /// Samples a second, each with every channel: 48 kHz for Opus.
    pub rate: Hz<u32>,
    /// Its channels, 1 to 8, in the order of a WAV file.
    pub channels: Channels,
    /// Its samples, each with every channel, as its last page counts them; none where that is lost or cannot be.
    pub samples: Option<Count<Sample, u64>>,
    /// Its tags, name and value, in the file's order: a known one by a plain name (`title`, `date`), any other by its key.
    pub tags: Vec<(String, String)>,
}

/// An Ogg file open for reading.
///
/// ```no_run
/// let mut file = sw_ogg::OggFile::open(std::fs::File::open("note.opus")?)?;
/// let mut block = Vec::new();
/// while let Some(first) = file.next_block(&mut block)? {
///     let samples = block.len() / usize::from(file.head().channels.get());
///     assert!(samples > 0, "a block from sample {} on", first.get());
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct OggFile<R> {
    pages: Pages<R>,
    packets: Packets,
    /// The last page of the sound, read but not decoded while the one after it is lacking.
    held: Option<Page>,
    decoder: Decoder,
    place: Place,
    head: Head,
    /// Which stream of the file is read.
    serial: u32,
    /// Where its pages of sound begin.
    sound_at: Bytes<u64>,
    /// What was left out of the headers.
    head_damage: Damage,
    /// What was left out so far.
    damage: Damage,
    /// The last page was read.
    is_over: bool,
}

impl<R> fmt::Debug for OggFile<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OggFile")
            .field("head", &self.head)
            .field("damage", &self.damage)
            .finish_non_exhaustive()
    }
}

/// An Ogg file on its way open, for a source whose bytes arrive in pieces.
///
/// Such a source answers a read it has no bytes for with an error of kind [WouldBlock](std::io::ErrorKind::WouldBlock),
/// having given none; it never says that its bytes end there. [Self::step] then fails with [OggError::Wanted], which names
/// the bytes, and goes on where it stopped when it is called again.
pub struct Opening<R> {
    /// The source, until the headers are read.
    pages: Option<Pages<R>>,
    headers: Reading,
    /// The file, once they are.
    file: Option<OggFile<R>>,
    /// What the end of the file said so far, once its start is read.
    end: Option<End>,
}

/// The end of a file.
struct End {
    /// The length of the file.
    len: Bytes<u64>,
    /// The position the last page of the sound says, of those read so far.
    granule: Option<i64>,
}

impl<R> fmt::Debug for Opening<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opening").field("file", &self.file).finish_non_exhaustive()
    }
}

impl<R: Read + Seek> Opening<R> {
    /// Begins to open the first sound in `source`, which stands at its start. Nothing is read yet.
    pub fn new(source: R) -> Self {
        Self {
            pages: Some(Pages::new(source)),
            headers: Reading::default(),
            file: None,
            end: None,
        }
    }

    /// Opens the file, from where the last call stopped: first its headers and its first page of sound, then its last page.
    ///
    /// # Errors
    ///
    /// [OggError::Wanted] for bytes that are not here yet: call it again once they are. Any other error is final: the source
    /// does not read, holds no Opus and no Vorbis, or nothing of it decodes. [OggError::Empty] also after the file was given.
    pub fn step(&mut self) -> Result<OggFile<R>, OggError> {
        if let Some(pages) = &mut self.pages {
            let headers = self.headers.read(pages)?;
            if let Some(pages) = self.pages.take() {
                self.file = Some(OggFile::new(pages, headers)?);
            }
        }
        let file = self.file.as_mut().ok_or(OggError::Empty)?;
        let end = match &mut self.end {
            Some(end) => end,
            none => none.insert(file.to_end()?),
        };
        file.read_len(end)?;
        file.rewind()?;
        self.file.take().ok_or(OggError::Empty)
    }
}

impl<R: Read + Seek> OggFile<R> {
    /// Opens the first sound in `source`, which stands at its start and has all its bytes; [Opening] is for one that has not.
    ///
    /// # Errors
    ///
    /// [OggError] for a source that does not read, holds no Opus and no Vorbis, or of which nothing decodes.
    pub fn open(source: R) -> Result<Self, OggError> {
        Opening::new(source).step()
    }

    /// The file of `pages` that begins with `headers`, at its first sample; its length is not known yet.
    fn new(pages: Pages<R>, headers: Headers) -> Result<Self, OggError> {
        let mut head_damage = Damage { skipped: pages.skipped(), ..Damage::default() };
        if headers.is_damaged {
            head_damage.lose();
        }
        let first = headers.first;
        let mut file = Self {
            decoder: Decoder::new(&first, &headers.setup)?,
            place: Place::new(first.channels(), first.pre_skip()),
            head: Head {
                codec: first.codec(),
                rate: first.rate(),
                channels: first.channels(),
                samples: None,
                tags: headers.tags,
            },
            pages,
            packets: Packets::default(),
            held: None,
            serial: headers.serial,
            sound_at: headers.sound_at,
            head_damage,
            damage: head_damage,
            is_over: false,
        };
        file.rewind()?;
        Ok(file)
    }

    /// Goes from the first sample to where the end of the file is read.
    fn to_end(&mut self) -> Result<End, OggError> {
        // the first page of sound says where the samples begin, which their number needs
        if self.next_block(&mut Vec::new())?.is_none() {
            return Err(OggError::Empty);
        }
        Ok(End { len: self.pages.seek_last()?, granule: None })
    }

    /// Reads the number of samples from the last page of the sound, `end` holding what was read of it before.
    fn read_len(&mut self, end: &mut End) -> Result<(), OggError> {
        self.pages.last_granule(self.serial, &mut end.granule)?;
        let samples = end.granule.and_then(|granule| self.place.samples_to(granule));
        let samples_max = SAMPLES_PER_BYTE_MAX.saturating_mul(end.len.get());
        self.head.samples = samples.filter(|samples| *samples <= samples_max);
        Ok(())
    }

    /// What the headers say of the sound.
    pub fn head(&self) -> &Head {
        &self.head
    }

    /// What was left out so far: all of it once [Self::next_block] answered none.
    pub fn damage(&self) -> Damage {
        self.damage
    }

    /// Goes back to the first sample.
    ///
    /// # Errors
    ///
    /// [OggError::Read] when the source does not seek.
    pub fn rewind(&mut self) -> Result<(), OggError> {
        self.pages.seek(self.sound_at)?;
        self.packets = Packets::default();
        self.held = None;
        self.decoder.reset();
        self.place.rewind();
        self.damage = self.head_damage;
        self.is_over = false;
        Ok(())
    }

    /// Replaces `out` with the next samples, the channels of each interleaved, full scale from -1 to 1: the index of the
    /// first, or none at the end. A jump of the index is a hole in the file.
    ///
    /// # Errors
    ///
    /// [OggError::Wanted] for bytes that are not here yet, [OggError::Read] when the source does not read: the same call then
    /// goes on where this one stopped. Damage is no error: [Self::damage] tells it.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<Index<Sample, u64>>, OggError> {
        out.clear();
        while !self.is_over {
            let Some(page) = self.next_page()? else {
                // what a cut page leaves at the end is no damage between two pages
                self.is_over = true;
                self.damage.is_cut = true;
                break;
            };
            if page.serial != self.serial {
                self.damage.has_more |= page.is_first();
                continue;
            }
            if page.is_last() {
                // before it is decoded, for this may have to be asked again
                match self.pages.page() {
                    Ok(next) => self.damage.has_more |= next.is_some_and(|next| next.is_first()),
                    Err(e) => {
                        self.held = Some(page);
                        return Err(e);
                    }
                }
                self.is_over = true;
            }
            let first = self.sound_of(&page, out);
            if first.is_some() {
                return Ok(first);
            }
        }
        out.clear();
        Ok(None)
    }

    /// The page held, or the next one of the file; none at its end.
    fn next_page(&mut self) -> Result<Option<Page>, OggError> {
        if let Some(page) = self.held.take() {
            return Ok(Some(page));
        }
        let page = self.pages.page()?;
        if page.is_some() {
            self.damage.skipped = self.head_damage.skipped + self.pages.skipped();
        }
        Ok(page)
    }

    /// Puts the samples of `page` that are heard into `out`: the index of the first, or none where there are none.
    fn sound_of(&mut self, page: &Page, out: &mut Vec<f32>) -> Option<Index<Sample, u64>> {
        out.clear();
        let taken = self.packets.take(page);
        if taken.is_broken {
            self.lose();
        }
        for packet in &taken.packets {
            if self.decoder.decode(packet, out).is_err() {
                self.lose();
            }
        }
        self.place.put((page.granule, page.is_last()), out)
    }

    /// Notes that packets are missing before the next one.
    fn lose(&mut self) {
        self.damage.lose();
        self.decoder.lose();
    }
}

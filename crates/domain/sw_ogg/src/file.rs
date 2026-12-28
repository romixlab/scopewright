//! An Ogg file open for reading: its head, then its samples page by page.

use crate::decode::Decoder;
use crate::head::Codec;
use crate::headers::Headers;
use crate::packets::Packets;
use crate::page::{Page, Pages};
use crate::place::Place;
use crate::{Damage, OggError};
use core::fmt;
use exact_units::units::{Channel, Sample};
use exact_units::{Bytes, Count, Hz, Index};
use std::io::{Read, Seek};

/// Most samples a byte of a file stands for: an Opus packet of one byte lasts up to 120 ms.
const SAMPLES_PER_BYTE_MAX: u64 = 5760;

/// What the headers of a file say of its sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// Its codec.
    pub codec: Codec,
    /// Samples a second, each with every channel: 48 kHz for Opus.
    pub rate: Hz<u32>,
    /// Its channels, 1 to 8, in the order of a WAV file.
    pub channels: Count<Channel, u8>,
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

impl<R: Read + Seek> OggFile<R> {
    /// Opens the first sound in `source`, which stands at its start.
    ///
    /// # Errors
    ///
    /// [OggError] for a source that does not read, holds no Opus and no Vorbis, or of which nothing decodes.
    pub fn open(source: R) -> Result<Self, OggError> {
        let mut pages = Pages::new(source);
        let headers = Headers::read(&mut pages)?;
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
            serial: headers.serial,
            sound_at: headers.sound_at,
            head_damage,
            damage: head_damage,
            is_over: false,
        };
        // the first page of sound says where the samples begin, which their number needs
        file.rewind()?;
        if file.next_block(&mut Vec::new())?.is_none() {
            return Err(OggError::Empty);
        }
        let (last, len) = file.pages.last_granule(file.serial)?;
        let samples = last.and_then(|granule| file.place.samples_to(granule));
        let samples_max = len.get().saturating_mul(SAMPLES_PER_BYTE_MAX);
        file.head.samples = samples.filter(|samples| samples.get() <= samples_max);
        file.rewind()?;
        Ok(file)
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
    /// [OggError::Read] when the source does not read. Damage is no error: [Self::damage] tells it.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<Index<Sample, u64>>, OggError> {
        out.clear();
        while !self.is_over {
            let Some(page) = self.pages.page()? else {
                // what a cut page leaves at the end is no damage between two pages
                self.is_over = true;
                self.damage.is_cut = true;
                break;
            };
            self.damage.skipped = Bytes::new(self.head_damage.skipped.get() + self.pages.skipped().get());
            if page.serial != self.serial {
                self.damage.has_more |= page.is_first();
                continue;
            }
            let first = self.sound_of(&page, out);
            if page.is_last() {
                self.is_over = true;
                self.damage.has_more |= self.pages.page()?.is_some_and(|next| next.is_first());
            }
            if first.is_some() {
                return Ok(first);
            }
        }
        out.clear();
        Ok(None)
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

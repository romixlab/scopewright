//! WAV files past 4 GiB: RF64 and BW64, whose lengths stand in a `ds64` chunk, and Sony Wave64, whose chunks have lengths of
//! 64 bits. A plain WAV file goes to `eventfull_symphonia`.

use crate::error::SoundFileError;
use crate::file::Opened;
use crate::head::{Ends, Head};
use crate::input::{Input, field, known, le16, le32, le64};
use crate::pcm::{ByteOrder, Number, Pcm, RawLayout};
use crate::tags::{Tags, text};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::Bytes;

/// Most chunks of a file looked at.
const CHUNKS_MAX: u32 = 1024;
/// Most bytes read of a chunk that is no sound.
const CHUNK_MAX: Bytes<u64> = Bytes::new(64 << 10);
/// What the length of a chunk of RF64 says when it stands in `ds64`.
const LEN_IN_DS64: u32 = u32::MAX;
/// What a Wave64 file begins with.
pub(crate) const W64_ID: [u8; 16] = *b"riff\x2e\x91\xcf\x11\xa5\xd6\x28\xdb\x04\xc1\x00\x00";
/// What the id of a chunk of Wave64 ends with, after the four letters of the chunk of WAV.
const W64_TAIL: [u8; 12] = *b"\xf3\xac\xd3\x11\x8c\xd1\x00\xc0\x4f\x8e\xdb\x8a";
/// Bytes of the id and length of a chunk of Wave64.
const W64_HEAD_LEN: Bytes<u64> = Bytes::new(24);
/// The chunks that are read, besides the sound.
const READ: [[u8; 4]; 5] = [*b"ds64", *b"fmt ", *b"LIST", *b"list", *b"bext"];
/// The fields of an `INFO` list, by the plain name of what they say.
const FIELDS: [([u8; 4], &str); 12] = [
    (*b"INAM", "title"),
    (*b"IART", "artist"),
    (*b"IPRD", "album"),
    (*b"ICMT", "comment"),
    (*b"ISBJ", "subject"),
    (*b"ICRD", "date"),
    (*b"ISFT", "encoder"),
    (*b"ITCH", "encoded by"),
    (*b"IENG", "engineer"),
    (*b"ICOP", "copyright"),
    (*b"IGNR", "genre"),
    (*b"IKEY", "keywords"),
];

/// Which of the two a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wide {
    Rf64,
    W64,
}

impl Wide {
    /// The container as a person knows it.
    const fn name(self) -> &'static str {
        match self {
            Self::Rf64 => "RF64",
            Self::W64 => "Wave64",
        }
    }

    /// Its short name.
    const fn short_name(self) -> &'static str {
        match self {
            Self::Rf64 => "rf64",
            Self::W64 => "w64",
        }
    }

    /// Where the first chunk stands.
    const fn first_chunk(self) -> u64 {
        match self {
            Self::Rf64 => 12,
            Self::W64 => 40,
        }
    }

    /// The chunk at `at`: its id, where its body begins, and its length.
    fn chunk(self, input: &mut Input, at: u64) -> Result<Option<([u8; 4], u64, u64)>, SoundFileError> {
        match self {
            Self::Rf64 => {
                let Some(head) = input.array::<8>(Bytes::new(at))? else {
                    return Ok(None);
                };
                let (id, len) = (field(&head, 0), le32(&head, 4));
                Ok(id.zip(len).map(|(id, len)| (id, at.saturating_add(8), u64::from(len))))
            }
            Self::W64 => {
                let Some(head) = input.array::<24>(Bytes::new(at))? else {
                    return Ok(None);
                };
                let is_known = head.get(4..16) == Some(W64_TAIL.as_slice());
                let id = if is_known { field(&head, 0) } else { Some([0; 4]) };
                // the length counts the id and itself
                let len = le64(&head, 16).and_then(|len| len.checked_sub(W64_HEAD_LEN.get()));
                Ok(id.zip(len).map(|(id, len)| (id, at.saturating_add(W64_HEAD_LEN.get()), len)))
            }
        }
    }

    /// Where the chunk after one that ends at `end` stands.
    const fn next(self, end: u64) -> Option<u64> {
        match self {
            Self::Rf64 => end.checked_next_multiple_of(2),
            Self::W64 => end.checked_next_multiple_of(8),
        }
    }
}

/// What the chunks of a file said.
#[derive(Default)]
struct Chunks {
    format: Option<RawLayout>,
    /// Where the sound stands, and its length.
    sound: Option<(u64, u64)>,
    /// The length of the sound that `ds64` says.
    long: Option<u64>,
    tags: Tags,
}

/// Opens the sound in `input`, a file of `wide`.
pub(crate) fn open(input: &mut Input, wide: Wide) -> Result<Opened, SoundFileError> {
    let mut chunks = Chunks::default();
    let mut at = Some(wide.first_chunk());
    for _ in 0..CHUNKS_MAX {
        let Some(from) = at.filter(|at| *at < input.len().get()) else {
            break;
        };
        let Some((id, body, len)) = wide.chunk(input, from)? else { break };
        let len = chunks.take(input, wide, (id, body, len))?;
        at = body.checked_add(len).and_then(|end| wide.next(end));
    }
    let layout = chunks.format.ok_or(SoundFileError::header(wide.name(), "it does not say its format"))?;
    let (from, len) = chunks.sound.ok_or(SoundFileError::header(wide.name(), "it has no sound"))?;
    let (pcm, damage) = Pcm::new(wide.name(), layout, input, (Bytes::new(from), Bytes::new(len)))?;
    let head = Head {
        container: wide.short_name(),
        codec: layout.number.name(layout.order),
        bits: Some(layout.bits()),
        encoding: layout.number.encoding(),
        shape: layout.shape,
        samples: Some(pcm.samples()),
        ends: Ends::Whole,
        tags: chunks.tags.into_list(),
    };
    Ok(Opened { head, body: pcm.into(), damage })
}

impl Chunks {
    /// Takes what the chunk `id` of `len` bytes from `body` on says: its true length.
    fn take(&mut self, input: &mut Input, wide: Wide, (id, body, len): ([u8; 4], u64, u64)) -> Result<u64, SoundFileError> {
        let mut bytes = Vec::new();
        if READ.contains(&id) {
            input.read(Bytes::new(body), Bytes::new(len.min(CHUNK_MAX.get()) as u32), &mut bytes)?;
        }
        match &id {
            b"ds64" => self.long = le64(&bytes, 8),
            b"fmt " => self.format = Some(format(&bytes, wide.name())?),
            b"LIST" | b"list" => info(&bytes, &mut self.tags),
            b"bext" => broadcast(&bytes, &mut self.tags),
            b"data" => return Ok(self.take_sound(wide, (body, len))),
            _ => {}
        }
        Ok(len)
    }

    /// Takes the place of the first sound, a chunk of `len` bytes from `body` on: its true length.
    fn take_sound(&mut self, wide: Wide, (body, len): (u64, u64)) -> u64 {
        if self.sound.is_some() {
            return len;
        }
        let is_long = wide == Wide::Rf64 && len == u64::from(LEN_IN_DS64);
        let len = if is_long { self.long.unwrap_or(len) } else { len };
        self.sound = Some((body, len));
        len
    }
}

/// How a `fmt ` chunk lays out the samples of a `container`.
fn format(chunk: &[u8], container: &'static str) -> Result<RawLayout, SoundFileError> {
    let wrong = |why| SoundFileError::header(container, why);
    let short = || wrong("its format is cut");
    let tag = match le16(chunk, 0).ok_or_else(short)? {
        // the extensible format says its tag in the first bytes of an id
        0xfffe => le16(chunk, 24).ok_or_else(short)?,
        tag => tag,
    };
    let shape = read_shape(chunk, container)?;
    let channels = usize::from(shape.channels.get());
    let stride = usize::from(le16(chunk, 12).ok_or_else(short)?);
    let bits = le16(chunk, 14).ok_or_else(short)?;
    let number = number(tag, stride / channels, container)?;
    if number.width() * channels != stride || usize::from(bits) > number.width() * 8 {
        return Err(wrong("the width of its samples contradicts itself"));
    }
    Ok(RawLayout { shape, number, order: ByteOrder::Little })
}

/// The channels and the rate a `fmt ` chunk of a `container` says.
fn read_shape(chunk: &[u8], container: &'static str) -> Result<SoundShape, SoundFileError> {
    let wrong = |why| SoundFileError::header(container, why);
    let short = || wrong("its format is cut");
    let channels = le16(chunk, 2).ok_or_else(short)?;
    let channels = NonZeroU16::new(channels).ok_or_else(|| wrong("it has no channels"))?;
    let rate = le32(chunk, 4).ok_or_else(short)?;
    let rate = NonZeroU32::new(rate).ok_or_else(|| wrong("it has no sample rate"))?;
    Ok(SoundShape { rate, channels })
}

/// How a `container` that names the codec `tag` stores a value of `width` bytes.
fn number(tag: u16, width: usize, container: &'static str) -> Result<Number, SoundFileError> {
    let number = match tag {
        1 if width == 1 => Some(Number::U8),
        1 => Number::integer(width),
        3 => Number::float(width),
        6 => Some(Number::ALaw),
        7 => Some(Number::MuLaw),
        _ => return Err(SoundFileError::codec(container, codec_name(tag))),
    };
    number.ok_or(SoundFileError::header(container, "its samples have a width that is not read"))
}

/// The codec a `fmt ` chunk names by `tag`.
fn codec_name(tag: u16) -> String {
    match tag {
        0x02 | 0x11 => "ADPCM".to_owned(),
        0x31 => "GSM 6.10".to_owned(),
        0x50 => "MPEG layer II".to_owned(),
        0x55 => "MP3".to_owned(),
        0xff | 0x1610 => "AAC".to_owned(),
        0x2000 => "AC-3".to_owned(),
        0x2001 => "DTS".to_owned(),
        _ => format!("the codec 0x{tag:04x}"),
    }
}

/// Keeps the fields of an `INFO` list in `tags`.
fn info(chunk: &[u8], tags: &mut Tags) {
    let Some(mut rest) = chunk.strip_prefix(b"INFO") else { return };
    while let (Some(id), Some(len)) = (field::<4>(rest, 0), le32(rest, 4)) {
        let Some(end) = usize::try_from(len).ok().and_then(|len| len.checked_add(8)) else {
            return;
        };
        let Some(value) = rest.get(8..end) else { return };
        let name = known(id, &FIELDS).map_or_else(|| text(&id), str::to_owned);
        tags.put(&name, &text(value));
        // a field is padded to an even length
        rest = rest.get(end.next_multiple_of(2)..).unwrap_or_default();
    }
}

/// Keeps the text of a Broadcast WAV chunk in `tags`.
fn broadcast(chunk: &[u8], tags: &mut Tags) {
    let part = |from: usize, to: usize| chunk.get(from..to).map(text).unwrap_or_default();
    let part = |from, to| part(from, to).trim_end_matches('\0').to_owned();
    tags.put("description", &part(0, 256));
    tags.put("originator", &part(256, 288));
    tags.put("originator reference", &part(288, 320));
    tags.put("origination", &format!("{} {}", part(320, 330), part(330, 338)));
}

#[cfg(test)]
mod tests {
    use super::{format, info};
    use crate::pcm::Number;
    use crate::tags::Tags;

    /// A `fmt ` chunk of 48 kHz.
    fn chunk((tag, channels, stride, bits): (u16, u16, u16, u16)) -> Vec<u8> {
        let rate = 48_000u32;
        let words = [stride.to_le_bytes(), bits.to_le_bytes()].concat();
        [
            &tag.to_le_bytes()[..],
            &channels.to_le_bytes(),
            &rate.to_le_bytes(),
            &[0; 4],
            &words,
        ]
        .concat()
    }

    #[test]
    fn a_format_is_read_or_named() {
        let number = |chunk: Vec<u8>| format(&chunk, "RF64").map(|layout| layout.number).map_err(|e| e.to_string());
        assert_eq!(number(chunk((1, 2, 6, 24))), Ok(Number::I24));
        assert_eq!(number(chunk((1, 1, 1, 8))), Ok(Number::U8));
        assert_eq!(number(chunk((3, 1, 8, 64))), Ok(Number::F64));
        assert_eq!(number(chunk((0x55, 2, 1, 0))), Err("the RF64 file holds MP3, which is not read".to_owned()));
        for wrong in [(1, 0, 2, 16), (1, 2, 5, 16), (1, 1, 2, 24), (3, 1, 3, 24)] {
            assert!(number(chunk(wrong)).is_err(), "{wrong:?}");
        }
        assert!(number(vec![1, 0, 1]).is_err(), "cut");
    }

    #[test]
    fn a_list_that_lies_about_its_length_gives_what_is_there() {
        let mut tags = Tags::default();
        info(b"INFOINAM\x05\0\0\0tone\0\0ICMT\xff\xff\xff\xffnever", &mut tags);
        assert_eq!(tags.into_list(), [("title".to_owned(), "tone".to_owned())]);
    }
}

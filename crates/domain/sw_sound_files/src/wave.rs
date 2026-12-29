//! WAV files, and those past 4 GiB: RF64 and BW64, whose lengths stand in a `ds64` chunk, and Sony Wave64, whose chunks have
//! lengths of 64 bits.

use crate::error::SoundFileError;
use crate::head::{Damage, Encoding, Ends, Head};
use crate::input::{Input, field, known, le16, le32, le64};
use crate::opened::Opened;
use crate::pcm::{ByteOrder, Number, Pcm, RawLayout};
use crate::tags::{Tags, text};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Sample};
use exact_units::{Bytes, Count};

/// Most chunks of a file looked at for its sound.
const CHUNKS_MAX: u32 = 1 << 16;
/// Most chunks of a file looked at for its tags, those before the sound among them.
const TAG_CHUNKS_MAX: u32 = 1024;
/// Most bytes read of a chunk of tags: the kind of a list, and 64 KiB.
const TAGS_LEN_MAX: Bytes<u64> = Bytes::new((64 << 10) + 4);
/// Most bytes read of any other chunk that is no sound.
const CHUNK_MAX: Bytes<u64> = Bytes::new(64);
/// What the length of a chunk of WAV says when its writer did not know it, as one that writes into a pipe.
const LEN_UNKNOWN: u32 = u32::MAX;
/// What the length of a chunk of RF64 says when it stands in `ds64`.
const LEN_IN_DS64: u32 = u32::MAX;
/// What a Wave64 file begins with.
pub(crate) const W64_ID: [u8; 16] = *b"riff\x2e\x91\xcf\x11\xa5\xd6\x28\xdb\x04\xc1\x00\x00";
/// What the id of a chunk of Wave64 ends with, after the four letters of the chunk of WAV.
const W64_TAIL: [u8; 12] = *b"\xf3\xac\xd3\x11\x8c\xd1\x00\xc0\x4f\x8e\xdb\x8a";
/// Bytes of the id and length of a chunk of Wave64.
const W64_HEAD_LEN: Bytes<u64> = Bytes::new(24);
/// The chunks of tags.
const TAGS: [[u8; 4]; 3] = [*b"LIST", *b"list", *b"bext"];
/// The other chunks that are read, besides the sound.
const READ: [[u8; 4]; 3] = [*b"ds64", *b"fmt ", *b"fact"];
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

/// Which of the three a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wave {
    /// The plain one.
    Riff,
    Rf64,
    W64,
}

impl Wave {
    /// The container as a person knows it.
    const fn name(self) -> &'static str {
        match self {
            Self::Riff => "WAV",
            Self::Rf64 => "RF64",
            Self::W64 => "Wave64",
        }
    }

    /// Its short name.
    const fn short_name(self) -> &'static str {
        match self {
            Self::Riff => "wave",
            Self::Rf64 => "rf64",
            Self::W64 => "w64",
        }
    }

    /// Where the first chunk stands, from the start of the file.
    const fn first_chunk(self) -> u64 {
        match self {
            Self::Riff | Self::Rf64 => 12,
            Self::W64 => 40,
        }
    }

    /// The chunk at `at`: its id, where its body begins, and its length.
    fn chunk(self, input: &mut Input, at: u64) -> Result<Option<([u8; 4], u64, u64)>, SoundFileError> {
        match self {
            Self::Riff | Self::Rf64 => {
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

    /// Where the chunk after one that ends at `end` stands, both from the start of the file.
    const fn next(self, end: u64) -> Option<u64> {
        match self {
            Self::Riff | Self::Rf64 => end.checked_next_multiple_of(2),
            Self::W64 => end.checked_next_multiple_of(8),
        }
    }
}

/// What the chunks of a file said.
#[derive(Default)]
struct Chunks {
    format: Option<Format>,
    sound: Option<Sound>,
    /// The length of the sound that `ds64` says.
    long: Option<u64>,
    /// The samples that `fact` says.
    fact: Option<u32>,
    tags: Tags,
}

/// What a `fmt ` chunk says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Format {
    layout: RawLayout,
    /// The bits a value uses of those it takes, where the chunk says it.
    used: Option<Count<Bit, u32>>,
}

/// Where the sound of a file stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sound {
    from: u64,
    /// None where its writer did not know it: the sound goes on to the end of the file.
    len: Option<u64>,
}

/// Opens the sound in `input`, a file of `wave` that begins at `start`.
pub(crate) fn open(input: &mut Input, wave: Wave, start: Bytes<u64>) -> Result<Opened, SoundFileError> {
    let chunks = read_chunks(input, wave, start.get())?;
    let format = chunks.format.ok_or(SoundFileError::header(wave.name(), "it does not say its format"))?;
    let sound = chunks.sound.ok_or(SoundFileError::header(wave.name(), "it has no sound"))?;
    let layout = format.layout;
    let there = input.len().get().saturating_sub(sound.from);
    let place = (Bytes::new(sound.from), Bytes::new(sound.len.unwrap_or(there)));
    let (mut pcm, mut damage) = Pcm::new(wave.name(), layout, input, place)?;
    let mut samples = Some(pcm.samples());
    if wave == Wave::Riff {
        // it says what it promises, and only its end says whether it holds that
        samples = promised(sound, layout, chunks.fact);
        damage = Damage::default();
        if let Some(samples) = samples {
            pcm.promise(samples);
        }
    }
    let head = Head {
        container: wave.short_name(),
        codec: layout.number.name(layout.order),
        bits: format.bits(wave),
        encoding: format.encoding(wave),
        shape: layout.shape,
        samples,
        ends: Ends::Whole,
        tags: chunks.tags.into_list(),
    };
    Ok(Opened { head, body: pcm.into(), damage })
}

/// The samples of `sound`, laid out as `layout`, that a plain WAV file promises; `fact` counts them where its writer did not
/// know how long the sound is.
fn promised(sound: Sound, layout: RawLayout, fact: Option<u32>) -> Option<Count<Sample, u64>> {
    let stride = layout.number.width() as u64 * u64::from(layout.shape.channels.get());
    let samples = match sound.len {
        Some(len) => Some(len / stride),
        None => fact.map(u64::from),
    };
    samples.map(Count::new)
}

/// Reads the chunks of `input`, a file of `wave` that begins at `start`.
fn read_chunks(input: &mut Input, wave: Wave, start: u64) -> Result<Chunks, SoundFileError> {
    let mut chunks = Chunks::default();
    let mut at = start.checked_add(wave.first_chunk());
    for n in 0..CHUNKS_MAX {
        let has_tags = n < TAG_CHUNKS_MAX;
        let is_over = chunks.sound.is_some() && chunks.format.is_some() && !has_tags;
        let Some(from) = at.filter(|at| *at < input.len().get() && !is_over) else {
            break;
        };
        let Some((id, body, len)) = wave.chunk(input, from)? else { break };
        let len_max = read_of(id, has_tags);
        let mut bytes = Vec::new();
        if len_max.get() > 0 {
            input.read(Bytes::new(body), Bytes::new(len.min(len_max.get()) as u32), &mut bytes)?;
        }
        let len = chunks.take(wave, (id, &bytes), (body, len))?;
        // chunks are padded from the start of the file
        let end = body.checked_add(len).and_then(|end| end.checked_sub(start));
        at = end.and_then(|end| wave.next(end)).and_then(|next| next.checked_add(start));
    }
    Ok(chunks)
}

/// Most bytes read of the chunk `id`: none of one that says nothing here, nor of tags where `has_tags` is false.
fn read_of(id: [u8; 4], has_tags: bool) -> Bytes<u64> {
    if READ.contains(&id) {
        CHUNK_MAX
    } else if TAGS.contains(&id) && has_tags {
        TAGS_LEN_MAX
    } else {
        Bytes::new(0)
    }
}

impl Chunks {
    /// Takes what the chunk `id` says in `bytes`, its first ones; it has `len` bytes from `body` on: its true length.
    fn take(&mut self, wave: Wave, (id, bytes): ([u8; 4], &[u8]), (body, len): (u64, u64)) -> Result<u64, SoundFileError> {
        match &id {
            b"ds64" => self.long = le64(bytes, 8),
            b"fact" if len == 4 => self.fact = le32(bytes, 0),
            // the sound is laid out as the format before it says
            b"fmt " if self.sound.is_none() || self.format.is_none() => self.format = Some(format(bytes, wave)?),
            b"LIST" | b"list" => info(bytes, &mut self.tags),
            b"bext" => broadcast(bytes, &mut self.tags),
            b"data" if self.sound.is_none() => {
                let len = self.sound_len(wave, len);
                self.sound = Some(Sound { from: body, len });
                return Ok(len.unwrap_or(u64::MAX));
            }
            _ => {}
        }
        Ok(len)
    }

    /// The true length of the sound in a chunk that says `len`; none where its writer did not know it.
    fn sound_len(&self, wave: Wave, len: u64) -> Option<u64> {
        match wave {
            Wave::Riff => Some(len).filter(|len| *len != u64::from(LEN_UNKNOWN)),
            Wave::Rf64 if len == u64::from(LEN_IN_DS64) => Some(self.long.unwrap_or(len)),
            Wave::Rf64 | Wave::W64 => Some(len),
        }
    }
}

impl Format {
    /// The bits of a value a head tells: of a plain WAV file those the chunk says are used, of the others those it takes.
    fn bits(self, wave: Wave) -> Option<Count<Bit, u32>> {
        match wave {
            Wave::Riff => self.used,
            Wave::Rf64 | Wave::W64 => Some(self.layout.bits()),
        }
    }

    /// How the samples come out: integers of a plain WAV file by the bits that are used.
    fn encoding(self, wave: Wave) -> Encoding {
        let is_integer = matches!(self.layout.number, Number::U8 | Number::I16 | Number::I24 | Number::I32);
        match self.used.filter(|_| wave == Wave::Riff && is_integer) {
            Some(used) => Encoding::of_bits(used),
            None => self.layout.number.encoding(),
        }
    }
}

/// What a `fmt ` chunk of a file of `wave` says.
fn format(chunk: &[u8], wave: Wave) -> Result<Format, SoundFileError> {
    let container = wave.name();
    let short = || SoundFileError::header(container, "its format is cut");
    let own = le16(chunk, 0).ok_or_else(short)?;
    // the extensible format says its tag in the first bytes of an id
    let is_extensible = own == 0xfffe;
    let tag = if is_extensible { le16(chunk, 24).ok_or_else(short)? } else { own };
    let shape = read_shape(chunk, container)?;
    let channels = usize::from(shape.channels.get());
    let stride = usize::from(le16(chunk, 12).ok_or_else(short)?);
    let bits = le16(chunk, 14).ok_or_else(short)?;
    let number = stored(tag, (channels, stride, bits), wave)?;
    let used = if is_extensible {
        le16(chunk, 18).filter(|used| (1..=bits).contains(used)).or(Some(bits))
    } else {
        // the plain format of floats and of the laws says nothing of its own
        (tag == 1).then_some(bits)
    };
    Ok(Format {
        layout: RawLayout { shape, number, order: ByteOrder::Little },
        used: used.map(|used| Count::new(u32::from(used))),
    })
}

/// How a file of `wave` stores a value of `bits` bits in the codec `tag`, a sample of `channels` values taking `stride` bytes.
fn stored(tag: u16, (channels, stride, bits): (usize, usize, u16), wave: Wave) -> Result<Number, SoundFileError> {
    // the bytes a plain WAV file says a sample takes are often wrong, so they count only where its bits fill no bytes
    let has_width = wave == Wave::Riff && bits > 0 && bits.is_multiple_of(8);
    let width = if has_width { usize::from(bits / 8) } else { stride / channels };
    let number = number(tag, width, wave.name())?;
    if (!has_width && number.width() * channels != stride) || usize::from(bits) > number.width() * 8 {
        return Err(SoundFileError::header(wave.name(), "the width of its samples contradicts itself"));
    }
    Ok(number)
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
    use super::{Wave, format, info};
    use crate::head::Encoding;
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
        let number = |chunk: Vec<u8>| format(&chunk, Wave::Rf64).map(|format| format.layout.number).map_err(|e| e.to_string());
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
    fn a_plain_wav_file_tells_the_bits_it_uses() {
        let read = |chunk: Vec<u8>| {
            let format = format(&chunk, Wave::Riff).unwrap_or_else(|e| panic!("{e}"));
            (format.layout.number, format.bits(Wave::Riff).map(|bits| bits.get()), format.encoding(Wave::Riff))
        };
        assert_eq!(read(chunk((1, 2, 6, 24))), (Number::I24, Some(24), Encoding::Int24));
        assert_eq!(read(chunk((1, 2, 1, 16))), (Number::I16, Some(16), Encoding::Int16), "a wrong stride");
        assert_eq!(read(chunk((3, 1, 4, 32))), (Number::F32, None, Encoding::Float32));
        // the extensible format: 20 bits in 3 bytes
        let mut wide = chunk((0xfffe, 1, 3, 24));
        wide.extend_from_slice(&[22, 0, 20, 0, 4, 0, 0, 0, 1, 0]);
        assert_eq!(read(wide.clone()), (Number::I24, Some(20), Encoding::Int24));
        let wide = format(&wide, Wave::Rf64).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(wide.bits(Wave::Rf64).map(|bits| bits.get()), Some(24));
        let error = format(&chunk((2, 1, 256, 4)), Wave::Riff).expect_err("not read");
        assert_eq!(error.to_string(), "the WAV file holds ADPCM, which is not read");
    }

    #[test]
    fn a_list_that_lies_about_its_length_gives_what_is_there() {
        let mut tags = Tags::default();
        info(b"INFOINAM\x05\0\0\0tone\0\0ICMT\xff\xff\xff\xffnever", &mut tags);
        assert_eq!(tags.into_list(), [("title".to_owned(), "tone".to_owned())]);
    }
}

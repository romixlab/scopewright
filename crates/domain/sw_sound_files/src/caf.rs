//! Core Audio files.

use crate::coded::{Codec, Coded, Kept, Packets, decoder};
use crate::config::{AAC_SAMPLES, of_aac, of_alac, of_stream};
use crate::error::SoundFileError;
use crate::file::{Body, Opened};
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, be32, be64, field};
use crate::pcm::{ByteOrder, Number, Pcm, RawLayout};
use crate::table::{Listed, PACKETS_MAX, TABLE_MAX, Table};
use crate::tags::{Tags, text};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use eventfull_symphonia::Encoding;
use exact_units::units::{Bit, Item, Sample};
use exact_units::{Bytes, Count};

const CONTAINER: &str = "CAF";
/// Most chunks of a file looked at.
const CHUNKS_MAX: u32 = 1024;
/// Most bytes read of a chunk that is no sound and no table.
const CHUNK_MAX: Bytes<u32> = Bytes::new(64 << 10);
/// The chunks that are read, besides the sound.
const READ: [[u8; 4]; 4] = [*b"desc", *b"pakt", *b"kuki", *b"info"];
/// Codecs that are not read, by name.
const UNREAD: [([u8; 4], &str); 5] = [
    (*b"aach", "HE-AAC"),
    (*b"aacp", "HE-AAC"),
    (*b"ima4", "ADPCM"),
    (*b".mp3", "MP3"),
    (*b"ac-3", "AC-3"),
];

/// What the chunk `desc` says.
#[derive(Debug, Clone, Copy)]
struct Description {
    rate: NonZeroU32,
    codec: [u8; 4],
    flags: u32,
    /// Bytes of a packet; none where they differ.
    packet_len: Option<Bytes<u32>>,
    /// Samples of a packet; none where they differ.
    samples: Option<Count<Sample, u32>>,
    channels: NonZeroU16,
    bits: Count<Bit, u32>,
}

/// What the chunks of a file said.
#[derive(Default)]
struct Chunks {
    description: Option<Description>,
    /// Where the sound stands, and its length: none for one that goes on to the end.
    sound: Option<(u64, Option<u64>)>,
    packets: Option<Vec<u8>>,
    /// What the decoder needs to know.
    cookie: Vec<u8>,
    tags: Tags,
}

/// Opens the sound in `input`, a Core Audio file.
pub(crate) fn open(input: &mut Input) -> Result<Opened, SoundFileError> {
    let mut chunks = read_chunks(input)?;
    let tags = core::mem::take(&mut chunks.tags).into_list();
    let wrong = |why| SoundFileError::header(CONTAINER, why);
    let description = chunks.description.ok_or_else(|| wrong("it does not say its format"))?;
    let (from, len) = chunks.sound.ok_or_else(|| wrong("it has no sound"))?;
    let there = input.len().get().saturating_sub(from);
    let sound = (Bytes::new(from), Bytes::new(len.unwrap_or(there)));
    if let Some((number, order)) = number(description)? {
        let layout = RawLayout { shape: description.shape(), number, order };
        let (pcm, damage) = Pcm::new(CONTAINER, layout, input, sound)?;
        let head = Head {
            container: "caf",
            codec: number.name(order),
            bits: Some(description.bits).filter(|bits| bits.get() > 0),
            encoding: number.encoding(),
            shape: layout.shape,
            samples: Some(pcm.samples()),
            ends: Ends::Whole,
            tags,
        };
        return Ok(Opened { head, body: pcm.into(), damage });
    }
    open_coded(input, &chunks, (description, sound), tags)
}

impl Description {
    const fn shape(self) -> SoundShape {
        SoundShape { rate: self.rate, channels: self.channels }
    }
}

fn read_chunks(input: &mut Input) -> Result<Chunks, SoundFileError> {
    let mut chunks = Chunks::default();
    let mut at = 8u64;
    for _ in 0..CHUNKS_MAX {
        let Some(head) = input.array::<12>(Bytes::new(at))? else { break };
        let (Some(id), Some(len)) = (field::<4>(&head, 0), be64(&head, 4)) else {
            break;
        };
        let body = at.saturating_add(12);
        if id == *b"data" {
            // a writer that stopped early leaves a length of -1; the sound then goes on to the end
            let len = (len != u64::MAX).then_some(len);
            // the count of its edits comes first
            chunks.sound = chunks.sound.or(Some((body.saturating_add(4), len.map(|len| len.saturating_sub(4)))));
            let Some(len) = len else { break };
            at = body.saturating_add(len);
            continue;
        }
        chunks.take(input, id, (body, len))?;
        at = body.saturating_add(len);
    }
    Ok(chunks)
}

impl Chunks {
    /// Takes what the chunk `id` of `len` bytes from `body` on says, where it is one that is read.
    fn take(&mut self, input: &mut Input, id: [u8; 4], (body, len): (u64, u64)) -> Result<(), SoundFileError> {
        if !READ.contains(&id) {
            return Ok(());
        }
        let max = if id == *b"pakt" { TABLE_MAX } else { CHUNK_MAX };
        if len > u64::from(max.get()) {
            return Err(SoundFileError::TooLong { container: CONTAINER, max });
        }
        let mut bytes = Vec::new();
        input.read(Bytes::new(body), Bytes::new(len as u32), &mut bytes)?;
        match &id {
            b"desc" => self.description = Some(describe(&bytes)?),
            b"pakt" => self.packets = Some(bytes),
            b"kuki" => self.cookie = bytes,
            _ => info(&bytes, &mut self.tags),
        }
        Ok(())
    }
}

/// What `chunk`, a `desc`, says.
fn describe(chunk: &[u8]) -> Result<Description, SoundFileError> {
    let wrong = |why| SoundFileError::header(CONTAINER, why);
    let short = || wrong("its format is cut");
    let word = |at| be32(chunk, at).ok_or_else(short);
    let hertz = be64(chunk, 0).map(f64::from_bits).ok_or_else(short)?;
    // the cast gives 0 for what is no rate
    let rate = NonZeroU32::new(hertz.round() as u32).ok_or_else(|| wrong("it has no sample rate"))?;
    let codec = field(chunk, 8).ok_or_else(short)?;
    let channels = u16::try_from(word(24)?).ok().and_then(NonZeroU16::new);
    Ok(Description {
        rate,
        codec,
        flags: word(12)?,
        packet_len: Some(Bytes::new(word(16)?)).filter(|len| len.get() > 0),
        samples: Some(Count::new(word(20)?)).filter(|samples| samples.get() > 0),
        channels: channels.ok_or_else(|| wrong("it has no channels, or more than 65535"))?,
        bits: Count::new(word(28)?),
    })
}

/// How the plain numbers `description` tells of are stored; none for a codec whose packets are decoded.
fn number(description: Description) -> Result<Option<(Number, ByteOrder)>, SoundFileError> {
    let order = if description.flags & 2 == 0 {
        ByteOrder::Big
    } else {
        ByteOrder::Little
    };
    let number = match &description.codec {
        b"lpcm" => plain(description)?,
        b"alaw" => Number::ALaw,
        b"ulaw" => Number::MuLaw,
        b"aac " | b"alac" => return Ok(None),
        code => return Err(SoundFileError::unread(CONTAINER, *code, &UNREAD)),
    };
    Ok(Some((number, order)))
}

/// How the integers or floats `description` tells of are stored.
fn plain(description: Description) -> Result<Number, SoundFileError> {
    let channels = u32::from(description.channels.get());
    let len = description.packet_len.map_or(0, Bytes::get);
    let width = if len.is_multiple_of(channels) {
        (len / channels) as usize
    } else {
        0
    };
    let is_float = description.flags & 1 != 0;
    let number = if is_float { Number::float(width) } else { Number::integer(width) };
    number.ok_or(SoundFileError::header(CONTAINER, "its samples have a width that is not read"))
}

/// Opens AAC or Apple Lossless as `description` tells, in the bytes of `sound`.
fn open_coded(
    input: &Input,
    chunks: &Chunks,
    (description, sound): (Description, (Bytes<u64>, Bytes<u64>)),
    tags: Vec<(String, String)>,
) -> Result<Opened, SoundFileError> {
    let is_aac = description.codec == *b"aac ";
    let (codec, shape, samples, encoding, bits, config) = if is_aac {
        // the stream's descriptor, or only the part for the decoder
        let is_stream = chunks.cookie.first() == Some(&3);
        let aac = if is_stream {
            of_stream(CONTAINER, &chunks.cookie)?
        } else {
            of_aac(CONTAINER, &chunks.cookie)?
        };
        (Codec::Aac, aac.shape, AAC_SAMPLES, Encoding::Float32, None, aac.config)
    } else {
        let alac = of_alac(CONTAINER, &chunks.cookie)?;
        (Codec::Alac, alac.shape, alac.samples, encoding_of(alac.bits), Some(alac.bits), alac.config)
    };
    let packets = list(chunks.packets.as_deref().unwrap_or_default(), (description, samples), sound)?;
    let table = PacketTable::read(chunks.packets.as_deref());
    let (kept, ends) = table.kept(packets.samples(), is_aac);
    let is_short = table.samples.is_some_and(|samples| kept.samples != Some(samples));
    let is_cut = is_short || packets.is_past(input.len());
    let head = Head {
        container: "caf",
        codec: if is_aac { "aac" } else { "alac" },
        bits,
        encoding,
        shape,
        samples: kept.samples,
        ends,
        tags,
    };
    let coded = Coded::new(Packets::Listed(packets), decoder(codec, &config)?, shape, kept);
    Ok(Opened {
        head,
        body: Body::from(coded),
        damage: Damage { is_cut, ..Damage::default() },
    })
}

/// How Apple Lossless of `bits` a value comes out.
pub(crate) const fn encoding_of(bits: Count<Bit, u32>) -> Encoding {
    match bits.get() {
        ..=16 => Encoding::Int16,
        17..=24 => Encoding::Int24,
        _ => Encoding::Int32,
    }
}

/// The head of the chunk `pakt`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PacketTable {
    /// The samples of the file's own.
    samples: Option<Count<Sample, u64>>,
    /// Those of the encoder before them.
    before: Count<Sample, u64>,
}

impl PacketTable {
    /// Bytes before the first packet.
    const LEN: Bytes<u32> = Bytes::new(24);

    fn read(chunk: Option<&[u8]>) -> Self {
        let samples = chunk.and_then(|chunk| be64(chunk, 8)).filter(|samples| *samples > 0);
        let before = chunk.and_then(|chunk| be32(chunk, 16)).and_then(|before| u32::try_from(before.cast_signed()).ok());
        Self {
            samples: samples.map(Count::new),
            before: Count::new(u64::from(before.unwrap_or(0))),
        }
    }

    /// Which of the `total` samples of the packets are the file's own.
    fn kept(self, total: Count<Sample, u64>, is_aac: bool) -> (Kept, Ends) {
        let Some(samples) = self.samples else {
            let ends = if is_aac { Ends::Unknown } else { Ends::Whole };
            return (Kept { skipped: Count::new(0), samples: Some(total) }, ends);
        };
        let skipped = self.before.get().min(total.get());
        let samples = samples.get().min(total.get() - skipped);
        let ends = if skipped == 0 && !is_aac { Ends::Whole } else { Ends::Cut };
        (Kept { skipped: Count::new(skipped), samples: Some(Count::new(samples)) }, ends)
    }
}

/// The packets in the bytes of `sound`, as `chunk`, a `pakt`, lists them. What `description` says of all of them the chunk
/// leaves out; a packet has at most `samples_max`.
fn list(
    chunk: &[u8],
    (description, samples_max): (Description, Count<Sample, u32>),
    (from, len): (Bytes<u64>, Bytes<u64>),
) -> Result<Table, SoundFileError> {
    let wrong = |why| SoundFileError::header(CONTAINER, why);
    let count: Count<Item, u64> = Count::new(match (be64(chunk, 0), description.packet_len) {
        (_, Some(packet)) => len.get() / u64::from(packet.get()),
        (Some(count), None) => count,
        (None, None) => return Err(wrong("it does not list its packets")),
    });
    if count.get() > u64::from(PACKETS_MAX) {
        return Err(wrong("it lists more packets than are read"));
    }
    let mut rest = chunk.get(PacketTable::LEN.get() as usize..).unwrap_or_default();
    let (mut at, mut packets) = (from.get(), Vec::new());
    for _ in 0..count.get() {
        let mut number = || variable(&mut rest);
        let Some(len) = description.packet_len.or_else(|| number().map(Bytes::new)) else {
            break;
        };
        let Some(samples) = description.samples.or_else(|| number().map(Count::new)) else {
            break;
        };
        let samples = Count::new(samples.get().min(samples_max.get()));
        packets.push(Listed { at: Bytes::new(at), len, samples });
        at = at.saturating_add(u64::from(len.get()));
    }
    if packets.is_empty() && count.get() > 0 {
        return Err(wrong("the list of its packets is cut"));
    }
    Ok(Table::new(packets))
}

/// Takes the number `bytes` begin with, 7 bits a byte.
fn variable(bytes: &mut &[u8]) -> Option<u32> {
    let mut value: u32 = 0;
    loop {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value = value.checked_mul(128)?.checked_add(u32::from(byte & 0x7f))?;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
}

/// Keeps the pairs of `chunk`, an `info`, in `tags`.
fn info(chunk: &[u8], tags: &mut Tags) {
    let mut parts = chunk.get(4..).unwrap_or_default().split(|byte| *byte == 0).map(text);
    while let (Some(name), Some(value)) = (parts.next(), parts.next()) {
        tags.put(&name, &value);
    }
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::{PacketTable, info, variable};
    use crate::head::Ends;
    use crate::tags::Tags;
    use exact_units::Count;

    #[test]
    fn a_number_of_a_packet_table_is_read_or_refused() {
        let mut bytes = &[0x05, 0x81, 0x00, 0xff, 0xff, 0xff, 0xff, 0x7f, 0x80][..];
        assert_eq!((variable(&mut bytes), variable(&mut bytes)), (Some(5), Some(128)));
        assert_eq!(variable(&mut bytes), None, "more than 32 bits");
    }

    #[test]
    fn a_packet_table_says_which_samples_count() {
        let mut chunk = [&3u64.to_be_bytes()[..], &2000u64.to_be_bytes(), &500u32.to_be_bytes(), &[0; 4]].concat();
        let (kept, ends) = PacketTable::read(Some(&chunk)).kept(Count::new(3072), true);
        assert_eq!((kept.skipped, kept.samples, ends), (Count::new(500), Some(Count::new(2000)), Ends::Cut));
        chunk[16] = 0xff;
        let (kept, _) = PacketTable::read(Some(&chunk)).kept(Count::new(1000), true);
        assert_eq!((kept.skipped, kept.samples), (Count::new(0), Some(Count::new(1000))), "a table that lies");
        assert_eq!(PacketTable::read(None).kept(Count::new(9), true).1, Ends::Unknown);
    }

    #[test]
    fn a_chunk_of_information_holds_pairs() {
        let mut tags = Tags::default();
        info(b"\0\0\0\x02title\0tone\0artist\0", &mut tags);
        assert_eq!(tags.into_list(), [("title".to_owned(), "tone".to_owned())]);
    }
}

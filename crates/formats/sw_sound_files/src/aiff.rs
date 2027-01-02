//! AIFF and AIFF-C files.

use crate::error::SoundFileError;
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, be16, be32, be64, field, known};
use crate::opened::Opened;
use crate::pcm::{ByteOrder, Number, Pcm, RawLayout};
use crate::tags::{Tags, text};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::units::Sample;
use exact_units::{Bytes, Count};

const CONTAINER: &str = "AIFF";
/// Most chunks of a file looked at.
const CHUNKS_MAX: u32 = 1024;
/// Most bytes read of a chunk that is no sound.
const CHUNK_MAX: Bytes<u64> = Bytes::new(4 << 10);
/// Bytes at the start of the chunk of sound that are none.
const SOUND_HEAD_LEN: Bytes<u64> = Bytes::new(8);
/// The chunks that tell of the sound.
const READ: [[u8; 4]; 2] = [*b"COMM", *b"SSND"];
/// The chunks of text, by the plain name of what they say.
const TEXTS: [([u8; 4], &str); 4] = [
    (*b"NAME", "title"),
    (*b"AUTH", "artist"),
    (*b"(c) ", "copyright"),
    (*b"ANNO", "comment"),
];
/// The codecs of AIFF-C that say how a value is stored; its highest byte comes first.
const NUMBERS: [([u8; 4], Number); 11] = [
    (*b"raw ", Number::U8),
    (*b"in24", Number::I24),
    (*b"in32", Number::I32),
    (*b"fl32", Number::F32),
    (*b"FL32", Number::F32),
    (*b"fl64", Number::F64),
    (*b"FL64", Number::F64),
    (*b"alaw", Number::ALaw),
    (*b"ALAW", Number::ALaw),
    (*b"ulaw", Number::MuLaw),
    (*b"ULAW", Number::MuLaw),
];

/// What the chunk `COMM` says.
struct Common {
    layout: RawLayout,
    samples: Count<Sample, u64>,
    /// The bits of a value that are used.
    bits: u16,
}

/// What the chunks of a file said.
#[derive(Default)]
struct Chunks {
    common: Option<Common>,
    /// Where the sound stands, and its length.
    sound: Option<(u64, u64)>,
    tags: Tags,
}

impl Chunks {
    fn read(input: &mut Input) -> Result<Self, SoundFileError> {
        let is_c = input.array::<4>(Bytes::new(8))? == Some(*b"AIFC");
        let mut chunks = Self::default();
        let (mut at, mut bytes) = (12u64, Vec::new());
        for _ in 0..CHUNKS_MAX {
            let Some(head) = input.array::<8>(Bytes::new(at))? else { break };
            let (Some(id), Some(len)) = (field::<4>(&head, 0), be32(&head, 4)) else {
                break;
            };
            let (body, len) = (at.saturating_add(8), u64::from(len));
            let name = known(id, &TEXTS);
            if name.is_some() || READ.contains(&id) {
                input.read(Bytes::new(body), Bytes::new(len.min(CHUNK_MAX.get()) as u32), &mut bytes)?;
            }
            if let Some(name) = name {
                chunks.tags.put(name, &text(&bytes));
            }
            chunks.take(id, &bytes, (body, len, is_c))?;
            at = body.saturating_add(len).next_multiple_of(2);
        }
        Ok(chunks)
    }

    /// Takes what the chunk `id` of `len` bytes from `body` on, which begins with `bytes`, says of the sound.
    fn take(&mut self, id: [u8; 4], bytes: &[u8], (body, len, is_c): (u64, u64, bool)) -> Result<(), SoundFileError> {
        if id == *b"COMM" {
            self.common = Some(read_common(bytes, is_c)?);
        }
        if id == *b"SSND" && self.sound.is_none() {
            // the sound may begin some bytes later, so that it is aligned
            let skipped = (SOUND_HEAD_LEN + Bytes::new(u64::from(be32(bytes, 0).unwrap_or(0)))).get();
            self.sound = Some((body.saturating_add(skipped), len.saturating_sub(skipped)));
        }
        Ok(())
    }
}

/// Opens the sound in `input`, an AIFF or AIFF-C file.
pub(crate) fn open(input: &mut Input) -> Result<Opened, SoundFileError> {
    let Chunks { common, sound, tags } = Chunks::read(input)?;
    let Some(Common { layout, samples, bits }) = common else {
        return Err(SoundFileError::header(CONTAINER, "it does not say its format"));
    };
    let is_silent = sound.is_none() && samples.get() == 0;
    let (from, len) = sound.or(is_silent.then_some((0, 0))).ok_or(SoundFileError::header(CONTAINER, "it has no sound"))?;
    let (mut pcm, mut damage) = Pcm::new(CONTAINER, layout, input, (Bytes::new(from), Bytes::new(len)))?;
    pcm.end_at(samples);
    damage = Damage { is_cut: pcm.samples().get() < samples.get(), ..damage };
    let head = Head {
        container: "aiff",
        codec: layout.number.name(layout.order),
        bits: Some(Count::new(u32::from(bits))),
        encoding: layout.number.encoding(),
        shape: layout.shape,
        samples: Some(pcm.samples()),
        ends: Ends::Whole,
        tags: tags.into_list(),
    };
    Ok(Opened { head, body: pcm.into(), damage })
}

/// What `chunk`, a `COMM` of AIFF or, `is_c`, of AIFF-C says.
fn read_common(chunk: &[u8], is_c: bool) -> Result<Common, SoundFileError> {
    let short = || SoundFileError::header(CONTAINER, "its format is cut");
    let samples = be32(chunk, 2).ok_or_else(short)?;
    let bits = be16(chunk, 6).ok_or_else(short)?;
    let shape = read_shape(chunk)?;
    let code = if is_c { field(chunk, 18).ok_or_else(short)? } else { *b"NONE" };
    // a value narrower than its bytes fills the high bits
    let width = usize::from(bits.div_ceil(8));
    let (number, order) = number(code, width)?;
    // a compressed value is stored in fewer bits than the chunk says
    let bits = if number.width() == width { bits } else { number.width() as u16 * 8 };
    let layout = RawLayout { shape, number, order };
    Ok(Common { layout, samples: Count::new(u64::from(samples)), bits })
}

/// The channels and the rate `chunk`, a `COMM`, says.
fn read_shape(chunk: &[u8]) -> Result<SoundShape, SoundFileError> {
    let wrong = |why| SoundFileError::header(CONTAINER, why);
    let short = || wrong("its format is cut");
    let channels = be16(chunk, 0).ok_or_else(short)?;
    let channels = NonZeroU16::new(channels).ok_or_else(|| wrong("it has no channels"))?;
    let exponent = be16(chunk, 8).ok_or_else(short)?;
    let mantissa = be64(chunk, 10).ok_or_else(short)?;
    let rate = rate(exponent, mantissa).ok_or_else(|| wrong("it has no sample rate"))?;
    Ok(SoundShape { rate, channels })
}

/// How the codec `code` stores values of `width` bytes.
fn number(code: [u8; 4], width: usize) -> Result<(Number, ByteOrder), SoundFileError> {
    let (number, order) = match &code {
        b"NONE" | b"twos" => (Number::integer(width), ByteOrder::Big),
        b"sowt" => (Number::integer(width), ByteOrder::Little),
        _ => {
            let number = known(code, &NUMBERS);
            let unread = || SoundFileError::unread(CONTAINER, code, &[(*b"ima4", "ADPCM")]);
            (Some(number.ok_or_else(unread)?), ByteOrder::Big)
        }
    };
    let number = number.ok_or(SoundFileError::header(CONTAINER, "its samples have a width that is not read"))?;
    Ok((number, order))
}

/// The sample rate of a float of 80 bits, to the nearest hertz; none for one that is no rate.
fn rate(exponent: u16, mantissa: u64) -> Option<NonZeroU32> {
    // the exponent of 1 is 16383, and the mantissa's highest bit is the whole one; a sign makes it larger
    let shift = 16_383u32.checked_add(63)?.checked_sub(u32::from(exponent))?;
    let half = 1u64.checked_shl(shift.checked_sub(1)?)?;
    let value = mantissa.saturating_add(half).checked_shr(shift)?;
    u32::try_from(value).ok().and_then(NonZeroU32::new)
}

#[cfg(test)]
mod tests {
    use super::{rate, read_common};
    use crate::pcm::{ByteOrder, Number};

    #[test]
    fn a_rate_of_80_bits_is_read() {
        let hertz = |exponent, mantissa| rate(exponent, mantissa).map(core::num::NonZeroU32::get);
        assert_eq!(hertz(0x400e, 0xac44_0000_0000_0000), Some(44_100));
        assert_eq!(hertz(0x400b, 0xfa00_0000_0000_0000), Some(8000));
        // 22254.545 Hz, of the first machines that wrote such files
        assert_eq!(hertz(0x400d, 0xaddd_1745_d174_5d17), Some(22_255));
        for (exponent, mantissa) in [(0, 0), (0x400e, 0), (0xc00e, 0xac44 << 48), (0x7fff, u64::MAX), (0x403e, u64::MAX)] {
            assert_eq!(hertz(exponent, mantissa), None);
        }
    }

    #[test]
    fn a_format_is_read_or_named() {
        let chunk = |bits: u8, code: &[u8]| [&[0, 2, 0, 0, 0, 9, 0, bits, 0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0], code].concat();
        let common = read_common(&chunk(20, b""), false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((common.layout.number, common.layout.order, common.bits), (Number::I24, ByteOrder::Big, 20));
        assert_eq!(common.samples.get(), 9);
        let common = read_common(&chunk(16, b"ulaw"), true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((common.layout.number, common.bits), (Number::MuLaw, 8));
        let error = |chunk: &[u8]| read_common(chunk, true).err().map(|e| e.to_string());
        assert_eq!(
            error(&chunk(16, b"Qcl\xff")).as_deref(),
            Some(r"the AIFF file holds the codec `Qcl\xff`, which is not read")
        );
        assert_eq!(
            error(&chunk(16, b"so")).as_deref(),
            Some("the header of the AIFF file is damaged: its format is cut")
        );
        assert!(error(&chunk(40, b"NONE")).is_some());
    }
}

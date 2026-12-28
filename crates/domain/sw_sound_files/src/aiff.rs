//! AIFF and AIFF-C files.

use crate::error::SoundFileError;
use crate::file::Opened;
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, be16, be32, be64, field};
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

/// What the chunk `COMM` says.
struct Common {
    layout: RawLayout,
    samples: Count<Sample, u64>,
    /// The bits of a value that are used.
    bits: u16,
}

/// Opens the sound in `input`, an AIFF or AIFF-C file.
pub(crate) fn open(input: &mut Input) -> Result<Opened, SoundFileError> {
    let is_c = input.array::<4>(Bytes::new(8))? == Some(*b"AIFC");
    let (mut common, mut sound, mut tags) = (None, None, Tags::default());
    let (mut at, mut bytes) = (12u64, Vec::new());
    for _ in 0..CHUNKS_MAX {
        let Some(head) = input.array::<8>(Bytes::new(at))? else { break };
        let (Some(id), Some(len)) = (field::<4>(&head, 0), be32(&head, 4)) else {
            break;
        };
        let (body, len) = (at.saturating_add(8), u64::from(len));
        if matches!(&id, b"COMM" | b"SSND" | b"NAME" | b"AUTH" | b"(c) " | b"ANNO") {
            input.read(Bytes::new(body), Bytes::new(len.min(CHUNK_MAX.get()) as u32), &mut bytes)?;
        }
        match &id {
            b"COMM" => common = Some(read_common(&bytes, is_c)?),
            // the sound may begin some bytes later, so that it is aligned
            b"SSND" if sound.is_none() => {
                let skipped = SOUND_HEAD_LEN.get() + u64::from(be32(&bytes, 0).unwrap_or(0));
                sound = Some((body.saturating_add(skipped), len.saturating_sub(skipped)));
            }
            b"NAME" => tags.put("title", &text(&bytes)),
            b"AUTH" => tags.put("artist", &text(&bytes)),
            b"(c) " => tags.put("copyright", &text(&bytes)),
            b"ANNO" => tags.put("comment", &text(&bytes)),
            _ => {}
        }
        at = body.saturating_add(len).next_multiple_of(2);
    }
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
    let wrong = |why| SoundFileError::header(CONTAINER, why);
    let short = || wrong("its format is cut");
    let channels = be16(chunk, 0).ok_or_else(short)?;
    let channels = NonZeroU16::new(channels).ok_or_else(|| wrong("it has no channels"))?;
    let samples = be32(chunk, 2).ok_or_else(short)?;
    let bits = be16(chunk, 6).ok_or_else(short)?;
    let exponent = be16(chunk, 8).ok_or_else(short)?;
    let mantissa = be64(chunk, 10).ok_or_else(short)?;
    let rate = rate(exponent, mantissa).ok_or_else(|| wrong("it has no sample rate"))?;
    // a value narrower than its bytes fills the high bits
    let width = usize::from(bits.div_ceil(8));
    let code = if is_c { field(chunk, 18).ok_or_else(short)? } else { *b"NONE" };
    let (number, order) = match &code {
        b"NONE" | b"twos" => (Number::integer(width), ByteOrder::Big),
        b"sowt" => (Number::integer(width), ByteOrder::Little),
        b"raw " => (Some(Number::U8), ByteOrder::Big),
        b"in24" => (Some(Number::I24), ByteOrder::Big),
        b"in32" => (Some(Number::I32), ByteOrder::Big),
        b"fl32" | b"FL32" => (Some(Number::F32), ByteOrder::Big),
        b"fl64" | b"FL64" => (Some(Number::F64), ByteOrder::Big),
        b"alaw" | b"ALAW" => (Some(Number::ALaw), ByteOrder::Big),
        b"ulaw" | b"ULAW" => (Some(Number::MuLaw), ByteOrder::Big),
        b"ima4" => return Err(SoundFileError::codec(CONTAINER, "ADPCM")),
        _ => return Err(SoundFileError::codec(CONTAINER, format!("the codec `{}`", code.escape_ascii()))),
    };
    let number = number.ok_or_else(|| wrong("its samples have a width that is not read"))?;
    // a compressed value is stored in fewer bits than the chunk says
    let bits = if number.width() == width { bits } else { number.width() as u16 * 8 };
    let layout = RawLayout { shape: SoundShape { rate, channels }, number, order };
    Ok(Common { layout, samples: Count::new(u64::from(samples)), bits })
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

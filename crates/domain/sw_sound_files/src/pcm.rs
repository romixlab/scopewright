//! Samples stored one after the other, each a number: of a container, or of a file of nothing else.

use crate::error::SoundFileError;
use crate::head::{Damage, Encoding};
use crate::input::Input;
use crate::sample::SampleValue;
use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Sample};
use exact_units::{Bytes, Count, Index};
use std::io;

/// Most channels of a file of plain numbers.
pub(crate) const CHANNELS_MAX: u16 = 1024;
/// Most bytes of samples a step reads: at least one sample of [CHANNELS_MAX] channels.
const BLOCK_MAX: Bytes<u32> = Bytes::new(64 << 10);

/// How a value is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    /// An integer of 8 bits, 128 being silence.
    U8,
    /// An integer of 8 bits.
    I8,
    /// An integer of 16 bits.
    I16,
    /// An integer of 24 bits in 3 bytes.
    I24,
    /// An integer of 32 bits.
    I32,
    /// A float of 32 bits, full scale 1.
    F32,
    /// A float of 64 bits, full scale 1.
    F64,
    /// G.711 A-law in a byte, 13 bits of range.
    ALaw,
    /// G.711 µ-law in a byte, 14 bits of range.
    MuLaw,
}

impl Number {
    /// Bytes a value takes.
    pub(crate) const fn width(self) -> usize {
        match self {
            Self::U8 | Self::I8 | Self::ALaw | Self::MuLaw => 1,
            Self::I16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// The integer of `width` bytes; none where that is no width of one.
    pub(crate) const fn integer(width: usize) -> Option<Self> {
        match width {
            1 => Some(Self::I8),
            2 => Some(Self::I16),
            3 => Some(Self::I24),
            4 => Some(Self::I32),
            _ => None,
        }
    }

    /// The float of `width` bytes; none where that is no width of one.
    pub(crate) const fn float(width: usize) -> Option<Self> {
        match width {
            4 => Some(Self::F32),
            8 => Some(Self::F64),
            _ => None,
        }
    }

    /// How samples stored so come out.
    pub(crate) const fn encoding(self) -> Encoding {
        match self {
            Self::U8 | Self::I8 => Encoding::Int8,
            Self::I16 | Self::ALaw | Self::MuLaw => Encoding::Int16,
            Self::I24 => Encoding::Int24,
            Self::I32 => Encoding::Int32,
            Self::F32 => Encoding::Float32,
            Self::F64 => Encoding::Float64,
        }
    }

    /// Its short name, as other readers call it.
    // spirit-level: allow(S0002) one name per way to store a value; a split would scatter them
    pub(crate) const fn name(self, order: ByteOrder) -> &'static str {
        match (self, order) {
            (Self::U8, _) => "pcm_u8",
            (Self::I8, _) => "pcm_s8",
            (Self::I16, ByteOrder::Little) => "pcm_s16le",
            (Self::I16, ByteOrder::Big) => "pcm_s16be",
            (Self::I24, ByteOrder::Little) => "pcm_s24le",
            (Self::I24, ByteOrder::Big) => "pcm_s24be",
            (Self::I32, ByteOrder::Little) => "pcm_s32le",
            (Self::I32, ByteOrder::Big) => "pcm_s32be",
            (Self::F32, ByteOrder::Little) => "pcm_f32le",
            (Self::F32, ByteOrder::Big) => "pcm_f32be",
            (Self::F64, ByteOrder::Little) => "pcm_f64le",
            (Self::F64, ByteOrder::Big) => "pcm_f64be",
            (Self::ALaw, _) => "pcm_alaw",
            (Self::MuLaw, _) => "pcm_mulaw",
        }
    }
}

/// Which byte of a number comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrder {
    /// The lowest, as in a WAV file.
    Little,
    /// The highest, as in an AIFF file.
    Big,
}

/// How a file of nothing but samples is laid out: whoever opens it says so, for the file does not. The channels of each
/// sample are interleaved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawLayout {
    /// Its rate and channels.
    pub shape: SoundShape,
    /// How a value is stored.
    pub number: Number,
    /// Which byte of a value comes first.
    pub order: ByteOrder,
}

impl RawLayout {
    /// Bytes a sample takes with every channel: at most 8 KiB, for a [Pcm] holds at most [CHANNELS_MAX] channels.
    fn stride(&self) -> usize {
        self.number.width() * usize::from(self.shape.channels.get())
    }

    /// Bits of a value.
    pub(crate) fn bits(&self) -> Count<Bit, u32> {
        Count::new(self.number.width() as u32 * 8)
    }
}

/// Plain numbers in a stretch of a file.
#[derive(Debug)]
pub(crate) struct Pcm {
    layout: RawLayout,
    /// Where they begin.
    from: Bytes<u64>,
    /// The samples that are there.
    samples: Count<Sample, u64>,
    /// The sample read next.
    next: Index<Sample, u64>,
    /// Samples are missing at the end, which only shows there.
    is_short: bool,
    bytes: Vec<u8>,
}

impl Pcm {
    /// The numbers laid out as `layout` in the `len` bytes of `input` from `from` on, and what of them is missing: a file
    /// that ends before is cut.
    ///
    /// # Errors
    ///
    /// The header of `container` is wrong when the sound has more than [CHANNELS_MAX] channels.
    pub(crate) fn new(
        container: &'static str,
        layout: RawLayout,
        input: &Input,
        (from, len): (Bytes<u64>, Bytes<u64>),
    ) -> Result<(Self, Damage), SoundFileError> {
        if layout.shape.channels.get() > CHANNELS_MAX {
            return Err(SoundFileError::header(container, "more than 1024 channels"));
        }
        let there = input.len().get().saturating_sub(from.get());
        let samples = len.get().min(there) / layout.stride() as u64;
        let damage = Damage { is_cut: there < len.get(), ..Damage::default() };
        let pcm = Self {
            layout,
            from,
            samples: Count::new(samples),
            next: Index::new(0),
            is_short: false,
            bytes: Vec::new(),
        };
        Ok((pcm, damage))
    }

    /// Says at the end that samples are missing, where fewer than `promised` are there.
    pub(crate) fn promise(&mut self, promised: Count<Sample, u64>) {
        self.is_short = self.samples < promised;
    }

    /// The samples that are there.
    pub(crate) const fn samples(&self) -> Count<Sample, u64> {
        self.samples
    }

    /// Leaves out what comes after `samples`.
    pub(crate) fn end_at(&mut self, samples: Count<Sample, u64>) {
        self.samples = Count::new(self.samples.get().min(samples.get()));
    }

    /// Goes to the sample `to`: false, and nothing changes, where the sound that is there ends before.
    pub(crate) fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        let is_there = to.get() <= self.samples.get();
        if is_there {
            self.next = to;
        }
        is_there
    }

    /// Goes back to the first sample.
    pub(crate) fn rewind(&mut self) {
        self.next = Index::new(0);
    }

    /// Replaces `out` with the next samples: the index of the first, or none at the end. A source that ends before its
    /// length said so ends them too, and `damage` says it. A step reads once, so one that failed is asked again whole.
    pub(crate) fn next_block<T: SampleValue>(
        &mut self,
        input: &mut Input,
        damage: &mut Damage,
        out: &mut Vec<T>,
    ) -> io::Result<Option<Index<Sample, u64>>> {
        out.clear();
        let stride = self.layout.stride();
        let first = self.next.get();
        let left = self.samples.get().saturating_sub(first);
        let count = left.min((BLOCK_MAX.get() as usize / stride) as u64);
        if count == 0 {
            damage.is_cut |= self.is_short;
            return Ok(None);
        }
        let at = self.from.get().saturating_add(first.saturating_mul(stride as u64));
        input.read_once(Bytes::new(at), Bytes::new((count as usize * stride) as u32), &mut self.bytes)?;
        let read = self.bytes.len() / stride;
        if (read as u64) < count {
            damage.is_cut = true;
            self.samples = Count::new(first + read as u64);
        }
        if read == 0 {
            return Ok(None);
        }
        put(self.bytes.get(..read * stride).unwrap_or_default(), self.layout, out);
        self.next = Index::new(first + read as u64);
        Ok(Some(Index::new(first)))
    }
}

/// Appends the values of `bytes`, laid out as `layout`, to `out`.
fn put<T: SampleValue>(bytes: &[u8], layout: RawLayout, out: &mut Vec<T>) {
    match layout.number {
        Number::U8 => out.extend(bytes.iter().map(|byte| T::of_int(i32::from(byte ^ 0x80) << 24))),
        Number::I8 => out.extend(bytes.iter().map(|byte| T::of_int(i32::from(*byte) << 24))),
        Number::ALaw => out.extend(bytes.iter().map(|byte| T::of_int(i32::from(of_a_law(*byte)) << 16))),
        Number::MuLaw => out.extend(bytes.iter().map(|byte| T::of_int(i32::from(of_mu_law(*byte)) << 16))),
        Number::I16 => put_words::<2, T>(bytes, layout.order, out, |[a, b]| T::of_int(i32::from_be_bytes([a, b, 0, 0]))),
        Number::I24 => put_words::<3, T>(bytes, layout.order, out, |[a, b, c]| T::of_int(i32::from_be_bytes([a, b, c, 0]))),
        Number::I32 => put_words::<4, T>(bytes, layout.order, out, |word| T::of_int(i32::from_be_bytes(word))),
        Number::F32 => put_words::<4, T>(bytes, layout.order, out, |word| T::of_float(f32::from_be_bytes(word))),
        // the nearest float of 32 bits, as every reader here gives a 64-bit one
        Number::F64 => put_words::<8, T>(bytes, layout.order, out, |word| T::of_float(f64::from_be_bytes(word) as f32)),
    }
}

/// Appends each `N` bytes of `bytes` to `out`, made a value by `of`, which takes the highest byte first.
fn put_words<const N: usize, T>(bytes: &[u8], order: ByteOrder, out: &mut Vec<T>, of: impl Fn([u8; N]) -> T) {
    let (words, _) = bytes.as_chunks::<N>();
    out.extend(words.iter().map(|word| {
        let mut word = *word;
        if order == ByteOrder::Little {
            word.reverse();
        }
        of(word)
    }));
}

/// The value of an A-law byte, G.711.
const fn of_a_law(byte: u8) -> i16 {
    let byte = byte ^ 0x55;
    let mantissa = ((byte & 0x0f) as i16) << 4;
    let value = match (byte >> 4) & 7 {
        0 => mantissa + 8,
        segment => (mantissa + 0x108) << (segment - 1),
    };
    if byte & 0x80 == 0 { -value } else { value }
}

/// The value of a µ-law byte, G.711.
const fn of_mu_law(byte: u8) -> i16 {
    let byte = !byte;
    let value = (((((byte & 0x0f) as i16) << 3) + 0x84) << ((byte >> 4) & 7)) - 0x84;
    if byte & 0x80 == 0 { value } else { -value }
}

#[cfg(test)]
mod tests {
    use super::{ByteOrder, Number, RawLayout, of_a_law, of_mu_law, put};
    use core::num::{NonZeroU16, NonZeroU32};
    use eventfull_sound::SoundShape;

    fn values(number: Number, order: ByteOrder, bytes: &[u8]) -> Vec<i32> {
        let shape = SoundShape { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN };
        let mut out = Vec::new();
        put(bytes, RawLayout { shape, number, order }, &mut out);
        out
    }

    #[test]
    fn a_number_of_each_kind_reads_at_full_scale() {
        use ByteOrder::{Big, Little};
        assert_eq!(values(Number::U8, Little, &[0, 128, 192]), [i32::MIN, 0, 1 << 30]);
        assert_eq!(values(Number::I8, Little, &[0x80, 0, 0x40]), [i32::MIN, 0, 1 << 30]);
        assert_eq!(values(Number::I16, Little, &[0x34, 0x12]), [0x1234 << 16]);
        assert_eq!(values(Number::I16, Big, &[0x12, 0x34]), [0x1234 << 16]);
        assert_eq!(values(Number::I24, Little, &[0x56, 0x34, 0x12]), [0x0012_3456 << 8]);
        assert_eq!(values(Number::I24, Big, &[0xff, 0xff, 0xff]), [-256]);
        assert_eq!(values(Number::I32, Big, &[0x12, 0x34, 0x56, 0x78]), [0x1234_5678]);
        assert_eq!(values(Number::F32, Little, &0.5f32.to_le_bytes()), [1 << 30]);
        assert_eq!(values(Number::F64, Big, &(-0.5f64).to_be_bytes()), [-1 << 30]);
    }

    // the values of the tables of G.711
    #[test]
    fn the_laws_give_the_values_of_their_tables() {
        assert_eq!([0x00, 0x80, 0x55, 0xd5, 0x2a, 0xaa].map(of_a_law), [-5504, 5504, -8, 8, -32_256, 32_256]);
        assert_eq!([0x00, 0x80, 0x7f, 0xff].map(of_mu_law), [-32_124, 32_124, 0, 0]);
    }
}

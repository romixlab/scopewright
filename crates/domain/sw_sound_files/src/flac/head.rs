//! What a FLAC file says of its whole sound, and the header each of its frames begins with.

use crate::input::{be16, be32, be64, field};
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Sample};
use exact_units::{Bytes, Count, Index};
use symphonia_core::checksum::Crc8Ccitt;
use symphonia_core::io::Monitor as _;

/// Bytes of the block that says it.
pub(super) const INFO_LEN: usize = 34;
/// Most bytes of a frame's header.
pub(super) const HEAD_MAX: usize = 16;

/// What the file says of its whole sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Info {
    /// The samples of its shortest frame, the last one aside, and of its longest.
    blocks: (Count<Sample, u16>, Count<Sample, u16>),
    /// Its longest frame; none where it does not say.
    pub(super) frame_max: Option<Bytes<u32>>,
    pub(super) shape: SoundShape,
    /// Bits of a value.
    pub(super) bits: Count<Bit, u32>,
    /// Its samples; none where it does not say.
    pub(super) samples: Option<Count<Sample, u64>>,
}

/// What the header of a frame says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameHead {
    /// Its number, or that of its first sample: it grows from frame to frame.
    pub(super) number: u64,
    /// Its first sample.
    pub(super) first: Index<Sample, u64>,
    pub(super) samples: Count<Sample, u32>,
}

impl Info {
    /// What `block` says; none where it contradicts itself.
    pub(super) fn of(block: &[u8; INFO_LEN]) -> Option<Self> {
        let blocks = (be16(block, 0)?, be16(block, 2)?);
        if blocks.0 < 16 || blocks.1 < blocks.0 {
            return None;
        }
        let frame_max = be32(block, 6)? & 0x00ff_ffff;
        // 20 bits of rate, 3 of channels, 5 of bits, 36 of samples
        let packed = be64(block, 10)?;
        let samples = packed & 0x000f_ffff_ffff;
        let shape = SoundShape {
            rate: NonZeroU32::new((packed >> 44) as u32)?,
            channels: NonZeroU16::MIN.saturating_add((packed >> 41) as u16 & 7),
        };
        Some(Self {
            blocks: (Count::new(blocks.0), Count::new(blocks.1)),
            frame_max: (frame_max > 0).then_some(Bytes::new(frame_max)),
            shape,
            bits: Count::new(((packed >> 36) as u32 & 0x1f) + 1),
            samples: (samples > 0).then_some(Count::new(samples)),
        })
    }

    /// The first header of a frame in `bytes` from `from` on that may follow a frame of the number `last`: its place, and what
    /// it says. One that `bytes` may end in is none yet, unless they end as the file does (`is_end`).
    pub(super) fn find(&self, bytes: &[u8], from: usize, last: Option<u64>, is_end: bool) -> Option<(usize, FrameHead)> {
        let stop = if is_end {
            bytes.len()
        } else {
            bytes.len().saturating_sub(HEAD_MAX - 1)
        };
        let starts = bytes.get(from..stop)?.iter().enumerate().filter(|(_, byte)| **byte == 0xff);
        starts.map(|(n, _)| from + n).find_map(|at| {
            let head = self.head(bytes.get(at..)?)?;
            let follows = last.is_none_or(|last| head.number > last || head.number == 0);
            follows.then_some((at, head))
        })
    }

    /// The header `bytes` begin with; none where they begin with none, or with one of another sound.
    pub(super) fn head(&self, bytes: &[u8]) -> Option<FrameHead> {
        let [first, second, sizes, kinds] = field::<4>(bytes, 0)?;
        if first != 0xff || second & 0xfc != 0xf8 || kinds & 1 != 0 {
            return None;
        }
        // frames of one length are counted themselves, others by their samples
        let is_fixed = self.blocks.0 == self.blocks.1;
        if is_fixed != (second & 1 == 0) {
            return None;
        }
        let (number, samples, rate) = Fields { bytes, at: 4 }.rest(sizes, self.shape.rate.get())?;
        if !self.has(samples, rate, kinds)? {
            return None;
        }
        Some(FrameHead { number, first: self.first_sample(number, is_fixed)?, samples })
    }

    /// Whether a frame of `samples` at `rate`, whose channels and bits `kinds` names, may be one of the sound.
    fn has(&self, samples: Count<Sample, u32>, rate: u32, kinds: u8) -> Option<bool> {
        let kind = (rate, channels(kinds >> 4)?, bits((kinds >> 1) & 7, self.bits.get())?);
        let own = (self.shape.rate.get(), self.shape.channels.get(), self.bits.get());
        Some(kind == own && samples.get() <= u32::from(self.blocks.1.get()))
    }

    /// The first sample of the frame `number`, counted in frames of one length (`is_fixed`) or in samples; none for a number
    /// the format does not hold.
    fn first_sample(&self, number: u64, is_fixed: bool) -> Option<Index<Sample, u64>> {
        let (end, len) = if is_fixed { (1 << 31, self.blocks.0.get()) } else { (1 << 36, 1) };
        (number < end).then(|| Index::new(number * u64::from(len)))
    }
}

/// The fields of a header after its first four bytes.
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Fields<'_> {
    /// The number, the samples and the rate of a frame whose header names the last two by `sizes`, in a file of the rate
    /// `own`; none where the header's checksum is wrong.
    fn rest(mut self, sizes: u8, own: u32) -> Option<(u64, Count<Sample, u32>, u32)> {
        let number = self.number()?;
        let samples = self.samples(sizes >> 4)?;
        let rate = self.rate(sizes & 15, own)?;
        (crc8(self.bytes.get(..self.at)?) == *self.bytes.get(self.at)?).then_some((number, samples, rate))
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = field(self.bytes, self.at)?;
        self.at += N;
        Some(bytes)
    }

    fn byte(&mut self) -> Option<u32> {
        self.take::<1>().map(|[byte]| u32::from(byte))
    }

    fn word(&mut self) -> Option<u32> {
        self.take().map(|word| u32::from(u16::from_be_bytes(word)))
    }

    /// A number written as UTF-8 writes a character, but of up to 36 bits.
    fn number(&mut self) -> Option<u64> {
        let [first] = self.take::<1>()?;
        let ones = first.leading_ones();
        if ones == 0 {
            return Some(u64::from(first));
        }
        if !(2..=7).contains(&ones) {
            return None;
        }
        let mut number = u64::from(first & (0x7f >> ones));
        for _ in 1..ones {
            number = number << 6 | u64::from(self.byte()? & 0x3f);
        }
        Some(number)
    }

    /// The samples of a frame that names their count by `code`.
    fn samples(&mut self, code: u8) -> Option<Count<Sample, u32>> {
        let samples = match code {
            1 => 192,
            2..=5 => 576 << (code - 2),
            6 => self.byte()? + 1,
            // 65,536 is over what a frame may hold
            7 => self.word().filter(|last| *last < 0xffff)? + 1,
            8..=15 => 256 << (code - 8),
            _ => return None,
        };
        Some(Count::new(samples))
    }

    /// The rate of a frame that names it by `code`, in a file of the rate `own`.
    // spirit-level: allow(S0002) one arm for each code of the format; a split would scatter them
    fn rate(&mut self, code: u8, own: u32) -> Option<u32> {
        Some(match code {
            0 => own,
            1 => 88_200,
            2 => 176_400,
            3 => 192_000,
            4 => 8000,
            5 => 16_000,
            6 => 22_050,
            7 => 24_000,
            8 => 32_000,
            9 => 44_100,
            10 => 48_000,
            11 => 96_000,
            12 => self.byte()? * 1000,
            13 => self.word()?,
            14 => self.word()? * 10,
            _ => return None,
        })
    }
}

/// The channels of a frame that names them by `code`: the last three store two as one and a difference.
fn channels(code: u8) -> Option<u16> {
    match code {
        0..=7 => Some(u16::from(code) + 1),
        8..=10 => Some(2),
        _ => None,
    }
}

/// The bits of a value of a frame that names them by `code`, in a file of `own` bits.
const fn bits(code: u8, own: u32) -> Option<u32> {
    match code {
        0 => Some(own),
        1 => Some(8),
        2 => Some(12),
        4 => Some(16),
        5 => Some(20),
        6 => Some(24),
        7 => Some(32),
        _ => None,
    }
}

/// The checksum of a header.
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = Crc8Ccitt::new(0);
    crc.process_buf_bytes(bytes);
    crc.crc()
}

#[cfg(test)]
mod tests {
    use super::{Fields, INFO_LEN, Info, crc8};
    use exact_units::{Count, Index};

    /// The block of a file of 44.1 kHz, both channels, 16 bits, frames of `blocks` samples and 1000 samples in all.
    fn info(blocks: (u16, u16)) -> Info {
        let mut block = [0; INFO_LEN];
        block[..2].copy_from_slice(&blocks.0.to_be_bytes());
        block[2..4].copy_from_slice(&blocks.1.to_be_bytes());
        block[10..18].copy_from_slice(&(44_100 << 44 | 1 << 41 | 15 << 36 | 1000u64).to_be_bytes());
        Info::of(&block).expect("a block")
    }

    /// The header `bytes` with its checksum.
    fn summed(bytes: &[u8]) -> Vec<u8> {
        [bytes, &[crc8(bytes)]].concat()
    }

    #[test]
    fn a_block_says_the_sound() {
        let info = info((4096, 4096));
        assert_eq!((info.shape.rate.get(), info.shape.channels.get(), info.bits.get()), (44_100, 2, 16));
        assert_eq!((info.samples, info.frame_max), (Some(Count::new(1000)), None));
        assert_eq!(Info::of(&[0; INFO_LEN]), None);
    }

    #[test]
    fn a_header_says_its_place() {
        let fixed = info((4096, 4096));
        let head = fixed.head(&summed(&[0xff, 0xf8, 0xc9, 0x18, 2])).expect("a header");
        assert_eq!((head.number, head.first, head.samples.get()), (2, Index::new(8192), 4096));
        // 1000 samples in two bytes, the rate in two bytes
        let last = fixed.head(&summed(&[0xff, 0xf8, 0x7d, 0x98, 0xc2, 0x80, 0x03, 0xe7, 0xac, 0x44]));
        assert_eq!(last.map(|head| (head.number, head.samples.get())), Some((128, 1000)));
        for (bytes, why) in [
            (vec![0xff, 0xf9, 0xc9, 0x18, 2], "it counts samples"),
            (vec![0xff, 0xf8, 0xca, 0x18, 2], "another rate"),
            (vec![0xff, 0xf8, 0xc9, 0x08, 2], "another count of channels"),
            (vec![0xff, 0xf8, 0xc9, 0x1c, 2], "other bits"),
            (vec![0xff, 0xf8, 0xd9, 0x18, 2], "too long a frame"),
            (vec![0xff, 0xf8, 0xc9, 0x18, 0x80], "no number"),
        ] {
            assert_eq!(fixed.head(&summed(&bytes)), None, "{why}");
        }
        assert_eq!(fixed.head(&[0xff, 0xf8, 0xc9, 0x18, 2, 0]), None, "a wrong checksum");
        let varied = info((16, 4096));
        let head = varied.head(&summed(&[0xff, 0xf9, 0xc9, 0x18, 0xc2, 0x80])).expect("a header");
        assert_eq!((head.first, head.samples.get()), (Index::new(128), 4096));
    }

    #[test]
    fn a_header_is_found_once_it_is_whole() {
        let info = info((4096, 4096));
        let mut bytes = [&[0xff, 0xff, 7][..], &summed(&[0xff, 0xf8, 0xc9, 0x18, 2])].concat();
        assert_eq!(info.find(&bytes, 0, None, false), None, "it may go on");
        assert_eq!(info.find(&bytes, 0, None, true).map(|(at, _)| at), Some(3));
        bytes.resize(30, 0);
        assert_eq!(info.find(&bytes, 0, Some(1), false).map(|(at, _)| at), Some(3));
        assert_eq!(info.find(&bytes, 0, Some(2), false), None, "it does not follow");
        assert_eq!(info.find(&bytes, 4, None, false), None);
        assert_eq!(info.find(&bytes, 40, None, false), None, "past the end");
    }

    #[test]
    fn a_number_has_up_to_36_bits() {
        let number = |bytes: &[u8]| Fields { bytes, at: 0 }.number();
        assert_eq!(number(&[0x7f]), Some(0x7f));
        assert_eq!(number(&[0xe2, 0x82, 0xac]), Some(0x20ac));
        assert_eq!(number(&[0xfe, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf]), Some((1 << 36) - 1));
        assert_eq!((number(&[0xff; 9]), number(&[0xc2])), (None, None));
    }
}

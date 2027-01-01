//! The value of a signal: nine levels a bit, in the four planes that [WaveLevels](sw_items::wave::WaveLevels) has.

use sw_items::wave::WaveWidth;

/// How many planes a value has.
pub(crate) const PLANES: usize = 4;
/// The bytes of a word of a plane.
const WORD_BYTES: usize = size_of::<u64>();
/// The bits of a hexadecimal digit.
const DIGIT_BITS: usize = 4;

/// The level of a bit. Its four lowest bits are the planes: value, other, weak, special.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level(u8);

/// Each level with its letter.
const LETTERS: [(u8, Level); 9] = [
    (b'0', Level(0b0000)),
    (b'1', Level(0b0001)),
    (b'Z', Level(0b0010)),
    (b'X', Level(0b0011)),
    (b'L', Level(0b0100)),
    (b'H', Level(0b0101)),
    (b'W', Level(0b0111)),
    (b'U', Level(0b1011)),
    (b'-', Level(0b1111)),
];

impl Level {
    /// Driven low.
    pub const ZERO: Self = Self(0b0000);
    /// Driven high.
    pub const ONE: Self = Self(0b0001);

    /// The level that `letter` stands for, in any case; none for another letter.
    pub fn of(letter: u8) -> Option<Self> {
        let letter = letter.to_ascii_uppercase();
        LETTERS.iter().find(|(known, _)| *known == letter).map(|(_, level)| *level)
    }

    /// Its letter: `0`, `1`, `Z`, `X`, `L`, `H`, `W`, `U` or `-`; `?` for planes that no level has.
    pub fn letter(self) -> char {
        LETTERS.iter().find(|(_, level)| *level == self).map_or('?', |(letter, _)| char::from(*letter))
    }

    /// Whether it is 0 or 1, driven strongly.
    pub fn is_driven(self) -> bool {
        self == Self::ZERO || self == Self::ONE
    }
}

/// The levels of a signal, bit 0 the lowest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Levels {
    width: WaveWidth,
    /// The planes value, other, weak and special, bit 0 the lowest of the first byte; empty where no bit is set.
    planes: [Vec<u8>; PLANES],
}

impl Levels {
    /// A value of `width` bits, all 0.
    pub fn zero(width: WaveWidth) -> Self {
        Self { width, planes: Default::default() }
    }

    /// The value that `digits` write, the highest bit first, for a signal of `width` bits, and whether higher bits that say
    /// something did not fit. A short one is filled as IEEE 1364 says: with 0 where its highest bit is 1, else with that bit.
    ///
    /// `None` without a digit, or with one that is no level.
    pub fn of(digits: &[u8], width: WaveWidth) -> Option<(Self, bool)> {
        let highest = Level::of(*digits.first()?)?;
        let filler = if highest == Level::ONE { Level::ZERO } else { highest };
        let mut levels = Self::zero(width);
        let bits = levels.bits();
        let mut is_cut = false;
        for (bit, digit) in digits.iter().rev().enumerate() {
            let level = Level::of(*digit)?;
            if bit < bits {
                levels.set(bit, level);
            } else {
                is_cut |= level != Level::ZERO && level != filler;
            }
        }
        if filler != Level::ZERO {
            (digits.len()..bits).for_each(|bit| levels.set(bit, filler));
        }
        Some((levels, is_cut))
    }

    /// The value in the planes `value`, `other`, `weak` and `special` of an item. A byte that lacks is 0, one too many is
    /// not read.
    pub fn of_planes(width: WaveWidth, planes: [&[u8]; PLANES]) -> Self {
        Self { width, planes: planes.map(<[u8]>::to_vec) }
    }

    /// How many bits it has.
    pub const fn width(&self) -> WaveWidth {
        self.width
    }

    /// Its planes: value, other, weak, special.
    pub fn into_planes(self) -> [Vec<u8>; PLANES] {
        self.planes
    }

    /// Its planes value, other, weak and special in words, bit 0 the lowest of the first one; `None` for one of zeros.
    pub(crate) fn words(&self) -> [Option<impl Iterator<Item = u64>>; PLANES] {
        let words = self.bits().div_ceil(WORD_BYTES * 8);
        self.planes.each_ref().map(|plane| {
            let is_any = plane.iter().any(|byte| *byte != 0);
            let word = move |place: usize| {
                let bytes = plane.iter().skip(place * WORD_BYTES).take(WORD_BYTES);
                bytes.zip(0_u32..).fold(0, |word, (byte, at)| word | u64::from(*byte) << (8 * at))
            };
            is_any.then(|| (0..words).map(word))
        })
    }

    fn bits(&self) -> usize {
        self.width.get() as usize
    }

    fn set(&mut self, bit: usize, level: Level) {
        let bytes = self.bits().div_ceil(8);
        for (place, plane) in self.planes.iter_mut().enumerate() {
            if (level.0 >> place) & 1 == 1 {
                plane.resize(bytes, 0);
                if let Some(byte) = plane.get_mut(bit / 8) {
                    *byte |= 1 << (bit % 8);
                }
            }
        }
    }

    /// The level of `bit`.
    pub fn level(&self, bit: usize) -> Level {
        let of = |(place, plane): (usize, &Vec<u8>)| ((plane.get(bit / 8).copied().unwrap_or(0) >> (bit % 8)) & 1) << place;
        Level(self.planes.iter().enumerate().map(of).sum())
    }

    /// The letters of its bits, the highest first: `01XZ`.
    pub fn letters(&self) -> String {
        (0..self.bits()).rev().map(|bit| self.level(bit).letter()).collect()
    }

    /// Whether every bit is 0 or 1, driven strongly.
    pub fn is_driven(&self) -> bool {
        let [_, others @ ..] = &self.planes;
        others.iter().all(|plane| plane.iter().all(|byte| *byte == 0))
    }

    /// Whether every bit is Z.
    pub fn is_open(&self) -> bool {
        (0..self.bits()).all(|bit| self.level(bit).letter() == 'Z')
    }

    /// The number its bits are; `None` where one is no 0 or 1, or where it is larger than an `i64`.
    pub fn number(&self) -> Option<i64> {
        let [value, ..] = &self.planes;
        let (low, high) = value.split_at(value.len().min(8));
        if !self.is_driven() || high.iter().any(|byte| *byte != 0) {
            return None;
        }
        let number = low.iter().rev().fold(0_u64, |number, byte| (number << 8) | u64::from(*byte));
        i64::try_from(number).ok()
    }

    /// As a person reads it: the letter of a single bit, else hexadecimal, `0x1F`. A digit whose bits are all the same letter is
    /// that letter, one of several letters is `?`.
    pub fn text(&self) -> String {
        if self.bits() == 1 {
            return self.level(0).letter().to_string();
        }
        let digits = self.bits().div_ceil(DIGIT_BITS);
        let digits = (0..digits).rev().map(|digit| self.digit(digit * DIGIT_BITS));
        core::iter::once("0x".to_owned()).chain(digits.map(String::from)).collect()
    }

    /// The digit of the bits from `low` on.
    fn digit(&self, low: usize) -> char {
        let bits = low..(low + DIGIT_BITS).min(self.bits());
        let first = self.level(low);
        if bits.clone().all(|bit| self.level(bit).is_driven()) {
            let number = bits.rev().fold(0, |number, bit| (number << 1) | u32::from(self.level(bit) == Level::ONE));
            return char::from_digit(number, 16).map_or('?', |digit| digit.to_ascii_uppercase());
        }
        if bits.clone().all(|bit| self.level(bit) == first) {
            first.letter()
        } else {
            '?'
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, Levels, WaveWidth};

    fn of(digits: &str, width: u32) -> (String, bool) {
        let (levels, is_cut) = Levels::of(digits.as_bytes(), WaveWidth::new(width)).expect("levels");
        (levels.letters(), is_cut)
    }

    #[test]
    fn each_of_the_nine_levels_keeps_its_letter() {
        assert_eq!(of("01ZXLHWU-", 9), ("01ZXLHWU-".to_owned(), false));
        assert_eq!(of("zx", 2), ("ZX".to_owned(), false), "small letters are the same");
        assert!(Levels::of(b"012", WaveWidth::new(3)).is_none() && Levels::of(b"", WaveWidth::new(3)).is_none());
        assert_eq!(Level::of(b'?'), None);
    }

    #[test]
    fn a_short_value_is_filled_by_its_highest_bit() {
        for (digits, whole) in [("1", "00000001"), ("01", "00000001"), ("x1", "XXXXXXX1"), ("z", "ZZZZZZZZ")] {
            assert_eq!(of(digits, 8), (whole.to_owned(), false), "{digits}");
        }
    }

    #[test]
    fn a_long_value_keeps_its_low_bits_and_says_so() {
        assert_eq!(of("0001", 2), ("01".to_owned(), false), "zeros say nothing");
        assert_eq!(of("111", 2), ("11".to_owned(), true));
        assert_eq!(of("x00", 2), ("00".to_owned(), false), "the filler says nothing more");
        assert_eq!(of("x100", 2), ("00".to_owned(), true));
    }

    #[test]
    fn a_value_is_told_in_hexadecimal() {
        let text = |digits: &str, width| Levels::of(digits.as_bytes(), WaveWidth::new(width)).expect("levels").0.text();
        assert_eq!(text("11111", 5), "0x1F");
        assert_eq!(text("x", 1), "X");
        assert_eq!(text("zzzz1010xxxx01x0", 16), "0xZAX?");
        let wide = Levels::of(&[b'1'; 65], WaveWidth::new(65)).expect("levels").0;
        assert_eq!(wide.number(), None, "it does not fit");
        assert_eq!(Levels::of(b"1010", WaveWidth::new(70)).expect("levels").0.number(), Some(10));
        assert_eq!(Levels::of(b"1x", WaveWidth::new(2)).expect("levels").0.number(), None);
    }

    #[test]
    fn a_wide_value_goes_into_words_and_a_plane_of_zeros_is_none() {
        let mut digits = vec![b'0'; 70];
        digits[0] = b'1';
        digits[69] = b'x';
        let (levels, _) = Levels::of(&digits, WaveWidth::new(70)).expect("levels");
        let words = levels.words().map(|plane| plane.map(Iterator::collect::<Vec<_>>));
        assert_eq!(words, [Some(vec![1, 1 << 5]), Some(vec![1, 0]), None, None]);
    }

    #[test]
    fn a_value_goes_through_its_planes() {
        let (levels, _) = Levels::of(b"01ZXLHWU-", WaveWidth::new(9)).expect("levels");
        let planes = levels.clone().into_planes();
        assert_eq!(Levels::of_planes(levels.width(), planes.each_ref().map(Vec::as_slice)), levels);
    }
}

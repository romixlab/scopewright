//! What a line can be at: two, four or nine levels, and what a decoder makes of them.

/// The levels a signal can have. Nothing here turns one alphabet into another by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alphabet {
    /// 0 and 1: pins that were sampled.
    Two,
    /// 0, 1, X and Z.
    Four,
    /// The nine of `std_logic` (IEEE 1164): U X 0 1 Z W L H and -.
    Nine,
}

/// A level of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Driven low.
    Zero,
    /// Driven high.
    One,
    /// Driven by nobody.
    Z,
    /// Driven, to nobody knows what.
    X,
    /// Pulled low.
    L,
    /// Pulled high.
    H,
    /// Pulled, to nobody knows what.
    W,
    /// Never driven so far.
    U,
    /// Does not matter.
    DontCare,
}

impl Level {
    /// Every level.
    pub const ALL: [Self; 9] = [
        Self::Zero,
        Self::One,
        Self::Z,
        Self::X,
        Self::L,
        Self::H,
        Self::W,
        Self::U,
        Self::DontCare,
    ];

    /// The smallest alphabet that has it.
    #[must_use]
    pub const fn alphabet(self) -> Alphabet {
        match self {
            Self::Zero | Self::One => Alphabet::Two,
            Self::Z | Self::X => Alphabet::Four,
            Self::L | Self::H | Self::W | Self::U | Self::DontCare => Alphabet::Nine,
        }
    }

    /// What a decoder reads: L as 0 and H as 1. `None` for any level that is neither, which is never guessed.
    #[must_use]
    pub const fn read(self) -> Option<bool> {
        match self {
            Self::Zero | Self::L => Some(false),
            Self::One | Self::H => Some(true),
            Self::Z | Self::X | Self::W | Self::U | Self::DontCare => None,
        }
    }
}

/// Up to 64 lines at one time, each 0, 1 or unknown; line 0 in bit 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Levels {
    value: u64,
    unknown: u64,
}

impl Levels {
    /// The lines whose level is 1 in `value`; those set in `unknown` are not known, whatever `value` says.
    #[must_use]
    pub const fn new(value: u64, unknown: u64) -> Self {
        Self { value: value & !unknown, unknown }
    }

    /// 1 for each line that is high.
    #[must_use]
    pub const fn value(self) -> u64 {
        self.value
    }

    /// 1 for each line whose level is not known.
    #[must_use]
    pub const fn unknown(self) -> u64 {
        self.unknown
    }

    /// The level of `line`; `None` when it is not known, or there is no such line.
    #[must_use]
    pub const fn of(self, line: u8) -> Option<bool> {
        if line >= 64 || (self.unknown >> line) & 1 == 1 {
            None
        } else {
            Some((self.value >> line) & 1 == 1)
        }
    }

    /// The same with `line` at `level`.
    #[must_use]
    pub const fn with(self, line: u8, level: Option<bool>) -> Self {
        let bit = if line < 64 { 1_u64 << line } else { 0 };
        let (value, unknown) = match level {
            Some(true) => (self.value | bit, self.unknown & !bit),
            Some(false) => (self.value & !bit, self.unknown & !bit),
            None => (self.value & !bit, self.unknown | bit),
        };
        Self { value, unknown }
    }

    /// 1 for each line that differs from `other`.
    #[must_use]
    pub const fn differs(self, other: Self) -> u64 {
        (self.value ^ other.value) | (self.unknown ^ other.unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_zero_one_and_their_weak_forms_are_read() {
        let read = Level::ALL.map(Level::read);
        assert_eq!(read, [Some(false), Some(true), None, None, Some(false), Some(true), None, None, None]);
    }

    #[test]
    fn an_unknown_line_has_no_level() {
        let levels = Levels::new(0b11, 0b10);
        assert_eq!((levels.of(0), levels.of(1), levels.of(2), levels.of(64)), (Some(true), None, Some(false), None));
        assert_eq!(levels.with(1, Some(true)), Levels::new(0b11, 0));
        assert_eq!(levels.differs(Levels::new(0b01, 0)), 0b10);
    }
}

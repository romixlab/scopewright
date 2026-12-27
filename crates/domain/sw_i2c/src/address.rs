//! The address of a chip on a bus, 7 bits or 10, in an order: what a list of chips is kept and looked up by (I2C-4).

use crate::text::address_text;
use core::fmt;
use sw_regmap::addresses::{ADDRESS_MAX, ADDRESS_MIN};
use ww_i2c::I2cAddress;

/// The address of a chip: those of 7 bits before those of 10, each by rising number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChipAddress {
    has_ten_bits: bool,
    number: u16,
}

impl ChipAddress {
    /// The 7-bit address `number`; `None` above 0x7F.
    pub fn seven(number: u8) -> Option<Self> {
        I2cAddress::seven(number).map(Self::from)
    }

    /// The 10-bit address `number`; `None` above 0x3FF.
    pub fn ten(number: u16) -> Option<Self> {
        I2cAddress::ten(number).map(Self::from)
    }

    /// The address as a transaction takes it.
    ///
    /// # Panics
    ///
    /// Never: an address is only made of one the bus has.
    pub fn on_bus(self) -> I2cAddress {
        let seven = u8::try_from(self.number).ok().filter(|_| !self.has_ten_bits).and_then(I2cAddress::seven);
        seven.or_else(|| I2cAddress::ten(self.number)).expect("made of an address of 7 or 10 bits")
    }

    /// The 7-bit address a usual chip has, 0x08 to 0x77; `None` for another one. A scan, a timer and the list of
    /// common chips know only these.
    pub fn usual(self) -> Option<u8> {
        let number = u8::try_from(self.number).ok().filter(|_| !self.has_ten_bits)?;
        (ADDRESS_MIN..=ADDRESS_MAX).contains(&number).then_some(number)
    }

    /// Whether it has 10 bits.
    pub const fn has_ten_bits(self) -> bool {
        self.has_ten_bits
    }

    /// As a file and the address field write it: two hex digits for 7 bits, three for 10.
    pub fn text(self) -> String {
        address_text(self.on_bus())
    }
}

impl From<I2cAddress> for ChipAddress {
    fn from(address: I2cAddress) -> Self {
        match address {
            I2cAddress::Seven(seven) => Self { has_ten_bits: false, number: seven.value().into() },
            I2cAddress::Ten(ten) => Self { has_ten_bits: true, number: ten.value() },
        }
    }
}

/// `0x4a` for 7 bits, `0x04a` for 10.
impl fmt::Display for ChipAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.has_ten_bits {
            write!(f, "0x{:03x}", self.number)
        } else {
            write!(f, "0x{:02x}", self.number)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::parse_address;

    #[test]
    fn every_address_reads_back_with_its_kind() {
        let seven = (0..=0x7f).filter_map(ChipAddress::seven);
        let all: Vec<_> = seven.chain((0..=0x3ff).filter_map(ChipAddress::ten)).collect();
        assert_eq!(all.len(), 0x80 + 0x400);
        assert!(all.is_sorted_by(|a, b| a < b), "no two are the same");
        for address in all {
            assert_eq!(ChipAddress::from(address.on_bus()), address);
            for text in [address.text(), address.to_string()] {
                assert_eq!(parse_address(&text).map(ChipAddress::from), Ok(address), "{text}");
            }
        }
    }

    #[test]
    fn only_seven_bits_from_0x08_to_0x77_are_usual() {
        let usual = |address: Option<ChipAddress>| address.expect("an address").usual();
        assert_eq!(usual(ChipAddress::seven(0x08)), Some(0x08));
        assert_eq!(usual(ChipAddress::seven(0x77)), Some(0x77));
        for other in [ChipAddress::seven(0x07), ChipAddress::seven(0x78), ChipAddress::ten(0x068)] {
            assert_eq!(usual(other), None);
        }
        assert_eq!((ChipAddress::seven(0x80), ChipAddress::ten(0x400)), (None, None));
    }
}

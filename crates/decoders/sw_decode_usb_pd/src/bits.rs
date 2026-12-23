//! The bit fields of the 32-bit objects of a message.

use alloc::vec::Vec;

/// A 32-bit object as on the wire.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bits(pub(crate) u32);

impl Bits {
    /// Bit `bit`, 0 to 31, is set.
    pub(crate) const fn flag(self, bit: u32) -> bool {
        self.field(bit, bit) == 1
    }

    /// Bits `high` to `low`, both included; `high` is at most 31 and not below `low`.
    pub(crate) const fn field(self, high: u32, low: u32) -> u32 {
        (self.0 >> low) & (u32::MAX >> (31 - (high - low)))
    }
}

/// The 32-bit objects in `bytes`, little endian; a rest shorter than an object is left out.
pub(crate) fn objects(bytes: &[u8]) -> Vec<u32> {
    let whole = bytes.chunks_exact(4).filter_map(|object| object.try_into().ok());
    whole.map(u32::from_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_includes_both_ends() {
        let bits = Bits(0x8001_00f0);
        assert_eq!(bits.field(31, 0), 0x8001_00f0);
        assert_eq!(bits.field(7, 4), 0xf);
        assert_eq!(bits.field(16, 8), 0x100);
        assert!(bits.flag(31));
        assert!(!bits.flag(0));
    }

    #[test]
    fn objects_are_little_endian_and_whole() {
        assert_eq!(objects(&[0x2c, 0x91, 0x01, 0x08, 0xff]), [0x0801_912c]);
    }
}

//! Where the bits of a signal lie in a frame, and how they are read.

use ww_si::units::{Bit, Byte};
use ww_si::{Count, Index, Range};

/// Bits of a byte.
const BYTE: u16 = 8;

/// The order of a signal's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrder {
    /// Intel: the lowest bits come first.
    Little,
    /// Motorola: the highest bits come first.
    Big,
}

/// The length of a signal: 1 to 64 bits.
pub type SignalBits = Count<Bit, u16, Range<1, 64>>;

/// The bits of a signal in a frame's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// The first bit as the file counts: bit 0 is the lowest of byte 0, bit 8 the lowest of byte 1. It is the lowest
    /// bit of an Intel signal and the highest of a Motorola one.
    pub start: Index<Bit, u16>,
    /// How many bits.
    pub length: SignalBits,
    /// The order of its bytes.
    pub order: ByteOrder,
}

impl Layout {
    /// The bits as an unsigned number; `None` when one of them lies past the end of `data`.
    pub fn read(&self, data: &[u8]) -> Option<u64> {
        match self.order {
            ByteOrder::Little => {
                let mut value = 0;
                for at in 0..self.length.get() {
                    value |= bit(data, self.start.get().checked_add(at)?)?.checked_shl(u32::from(at))?;
                }
                Some(value)
            }
            ByteOrder::Big => {
                let mut value = 0;
                let mut at = Some(self.start.get());
                for _ in 0..self.length.get() {
                    let place = at?;
                    value = (value << 1) | bit(data, place)?;
                    at = below(place);
                }
                Some(value)
            }
        }
    }

    /// How many bytes of data the signal needs; `None` when its bits run out of every frame.
    pub fn needs(&self) -> Option<Count<Byte, u16>> {
        let last = match self.order {
            ByteOrder::Little => self.start.get().checked_add(self.length.get().checked_sub(1)?)?,
            ByteOrder::Big => {
                // counted from the highest bit of byte 0 on, a Motorola signal is one run of bits
                let start = self.start.get();
                let run = (start / BYTE * BYTE).checked_add(BYTE - 1 - start % BYTE)?;
                run.checked_add(self.length.get().checked_sub(1)?)?
            }
        };
        Some(Count::new(last / BYTE + 1))
    }
}

/// Bit `at` of `data` as 0 or 1.
fn bit(data: &[u8], at: u16) -> Option<u64> {
    let byte = data.get(usize::from(at / BYTE))?;
    Some(u64::from(byte >> (at % BYTE) & 1))
}

/// The bit after bit `at` of a Motorola signal: the next lower one, or the highest of the next byte.
fn below(at: u16) -> Option<u16> {
    if at.is_multiple_of(BYTE) {
        at.checked_add(2 * BYTE - 1)
    } else {
        Some(at - 1)
    }
}

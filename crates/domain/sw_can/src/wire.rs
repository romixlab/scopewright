//! How long a classic CAN frame takes on the bus, as ISO 11898-1 lays it out: the bits from its start of frame to the
//! end of its CRC with the stuff bits the transmitter puts in, then the CRC delimiter, the acknowledge slot and its
//! delimiter, and the end of frame. A tick of the host clock is a nanosecond.
//!
//! The stuff bits depend on the frame's identifier, data and CRC, so the count is exact for one frame: a bus monitor
//! that knows a frame's start knows its end.

use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::prefix::One;
use ww_si::units::{Baud, Bit};
use ww_si::{Count, Fixed, Nanos};

/// Bits after the CRC: its delimiter, the acknowledge slot and delimiter, and the 7 of the end of frame.
const TAIL_BITS: u32 = 1 + 2 + 7;

/// Equal bits in a row after which the transmitter puts in one of the other level.
const STUFF_RUN: u32 = 5;

/// The CRC-15 polynomial of classic CAN, `x^15 + x^14 + x^10 + x^8 + x^7 + x^4 + x^3 + 1`.
const CRC15: u16 = 0x4599;

/// Most bits before stuffing: an extended frame's 39 header bits, 64 data bits and 15 CRC bits.
const STUFFED_FIELD_MAX: usize = 39 + 64 + 15;

/// The bits of `frame` on the bus from its start of frame to the end of its end of frame; `None` for a CAN FD frame,
/// whose data phase may run at another bit rate.
#[must_use]
pub fn frame_bits(frame: &FrameOwned) -> Option<Count<Bit, u32>> {
    let mut bits = Bits::default();
    bits.push(false, Count::new(1));
    let remote = match frame.kind {
        FrameKind::Data | FrameKind::DataLongDlc { .. } => false,
        FrameKind::Remote { .. } => true,
        FrameKind::Fd { .. } => return None,
    };
    match frame.id {
        CanId::Standard(id) => {
            bits.push_value(u32::from(id.value()), 11);
            bits.push(remote, Count::new(1));
            bits.push(false, Count::new(2));
        }
        CanId::Extended(id) => {
            bits.push_value(id.value() >> 18, 11);
            bits.push(true, Count::new(2));
            bits.push_value(id.value(), 18);
            bits.push(remote, Count::new(1));
            bits.push(false, Count::new(2));
        }
    }
    bits.push_value(u32::from(dlc(frame)), 4);
    if !remote {
        frame.data.iter().for_each(|byte| bits.push_value(u32::from(*byte), 8));
    }
    let crc = bits.crc();
    bits.push_value(u32::from(crc), 15);
    Some(Count::new(bits.stuffed() + TAIL_BITS))
}

/// How long `frame` takes on a bus of `rate`; `None` for a CAN FD frame or a rate of 0.
#[must_use]
pub fn frame_time(frame: &FrameOwned, rate: Fixed<Baud, One, u32>) -> Option<Nanos<i64>> {
    let time = i64::from(frame_bits(frame)?.get()).checked_mul(1_000_000_000)?.checked_div(i64::from(rate.get()))?;
    Some(Nanos::new(time))
}

/// The data length code a frame sends.
fn dlc(frame: &FrameOwned) -> u8 {
    match frame.kind {
        FrameKind::Remote { len } | FrameKind::DataLongDlc { dlc: len } => len.value(),
        // A classic data frame holds 0 to 8 bytes.
        FrameKind::Data | FrameKind::Fd { .. } => u8::try_from(frame.data.len()).unwrap_or(u8::MAX).min(8),
    }
}

/// The bits a transmitter stuffs, most significant first; `true` is recessive.
#[derive(Default)]
struct Bits {
    bits: Vec<bool>,
}

impl Bits {
    /// Appends `count` bits of `level`.
    fn push(&mut self, level: bool, count: Count<Bit, u32>) {
        self.bits.extend((0..count.get()).map(|_| level));
    }

    /// Appends the low `width` bits of `value`, the most significant first.
    fn push_value(&mut self, value: u32, width: u32) {
        self.bits.extend((0..width).rev().map(|at| value >> at & 1 == 1));
        debug_assert!(self.bits.len() <= STUFFED_FIELD_MAX, "a classic frame's stuffed fields: {}", self.bits.len());
    }

    /// The CRC-15 of the bits so far.
    fn crc(&self) -> u16 {
        self.bits.iter().fold(0_u16, |crc, &bit| {
            let next = bit ^ (crc >> 14 & 1 == 1);
            let shifted = crc << 1 & 0x7FFF;
            if next { shifted ^ CRC15 } else { shifted }
        })
    }

    /// How many bits they take with the stuff bits put in.
    fn stuffed(&self) -> u32 {
        let (mut total, mut run, mut last) = (0_u32, 0_u32, None);
        for &bit in &self.bits {
            if last == Some(bit) {
                run += 1;
            } else {
                (run, last) = (1, Some(bit));
            }
            total += 1;
            if run == STUFF_RUN {
                // The stuff bit is of the other level and starts the next run.
                total += 1;
                (run, last) = (1, Some(!bit));
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::{Bits, frame_bits, frame_time};
    use ww_api::prelude::{MaxLen, U4, U11, U29};
    use ww_can_bus::{CanId, FrameKind, FrameOwned};
    use ww_si::Count;
    use ww_si::Fixed;

    fn frame(id: CanId, kind: FrameKind, data: &[u8]) -> FrameOwned {
        FrameOwned {
            id,
            kind,
            data: MaxLen::new(data.to_vec()).expect("at most 64 bytes"),
        }
    }

    fn standard(id: u16) -> CanId {
        CanId::Standard(U11::new(id).expect("11 bits"))
    }

    fn bits(frame: &FrameOwned) -> Option<u32> {
        frame_bits(frame).map(|bits| bits.get())
    }

    #[test]
    fn the_crc_divides_the_field_it_closes() {
        // CRC-15 starts at 0 and adds nothing at its end: the field with its CRC appended leaves no remainder.
        for data in [&[][..], &[0x55_u8], &[0xFF; 8], &[0x00, 0x01, 0x80, 0x7F]] {
            let mut field = Bits::default();
            field.push(false, Count::new(1));
            field.push_value(0x123, 11);
            field.push(false, Count::new(3));
            field.push_value(u32::try_from(data.len()).expect("a few bytes"), 4);
            data.iter().for_each(|byte| field.push_value(u32::from(*byte), 8));
            let crc = field.crc();
            assert_ne!(crc, 0, "a field with a start of frame has a CRC");
            field.push_value(u32::from(crc), 15);
            assert_eq!(field.crc(), 0, "no remainder after {data:?} and its CRC");
        }
    }

    #[test]
    fn stuffing_puts_one_bit_after_five_equal_ones() {
        let mut run = Bits::default();
        run.push(false, Count::new(5));
        assert_eq!(run.stuffed(), 6, "five dominant bits, then a stuff bit");
        run.push(true, Count::new(4));
        assert_eq!(run.stuffed(), 11, "the stuff bit begins the next run of recessive bits: 1 + 4 make five");
        let mut alternating = Bits::default();
        (0..20).for_each(|k| alternating.push(k % 2 == 0, Count::new(1)));
        assert_eq!(alternating.stuffed(), 20, "no run, no stuff bit");
    }

    #[test]
    fn a_frame_takes_its_fields_its_stuff_bits_and_its_tail() {
        let empty = bits(&frame(standard(0x555), FrameKind::Data, &[])).expect("classic");
        // 19 header bits and 15 CRC bits, the 10 of the tail: 44 without stuffing.
        assert!((44..=44 + 7).contains(&empty), "an empty standard frame: {empty} bits");
        let full = bits(&frame(standard(0x7FF), FrameKind::Data, &[0xFF; 8])).expect("classic");
        assert!(full > 44 + 64 + 64 / 5 - 1, "eight recessive bytes stuff a bit every five: {full}");
        let extended = CanId::Extended(U29::new(0x1ABC_DEF0).expect("29 bits"));
        let longer = bits(&frame(extended, FrameKind::Data, &[])).expect("classic");
        assert!(longer >= empty + 20, "an extended identifier adds 20 bits: {longer} against {empty}");
        let remote = bits(&frame(standard(0x555), FrameKind::Remote { len: U4::new(8).expect("4 bits") }, &[]));
        assert!(remote.is_some_and(|bits| bits < empty + 8), "a remote frame sends no data");
        let fd = frame(standard(0x10), FrameKind::Fd { brs: true, esi: false }, &[1; 12]);
        assert_eq!(bits(&fd), None, "FD frames are not timed");
    }

    #[test]
    fn a_frame_takes_its_bits_over_the_bit_rate() {
        let frame = frame(standard(0x100), FrameKind::Data, &[0x12, 0x34]);
        let bits = i64::from(bits(&frame).expect("classic"));
        let time = frame_time(&frame, Fixed::new(500_000)).expect("timed");
        assert_eq!(time.get(), bits * 2_000, "2 µs a bit at 500 kbit/s");
        assert_eq!(frame_time(&frame, Fixed::new(0)), None, "no rate, no time");
    }
}

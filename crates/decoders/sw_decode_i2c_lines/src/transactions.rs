//! The bus as starts, stops and bits: which byte is what, and where one call ends and the next begins.

use crate::call::{Addressed, Call, Next};
use crate::fault::{Fault, Mark};
use sw_decode_api::Output;
use sw_lines::TimeBase;
use ww_i2c::I2cAddress;

/// The bits of a byte before its acknowledge.
const BYTE_BITS: u8 = 8;
/// The first five bits of the upper half of a 10-bit address.
const TEN_BIT: u8 = 0b1111_0000;
/// Where these bits are.
const TEN_BIT_MASK: u8 = 0b1111_1000;

/// Where calls are written to.
pub(crate) struct Sink<'a> {
    pub(crate) base: &'a TimeBase,
    pub(crate) out: &'a mut dyn Output,
}

/// The call that is open, and the byte the bus is in.
#[derive(Debug, Default)]
pub(crate) struct Transactions {
    open: Option<Call>,
    /// The bits of the byte so far, the highest first.
    byte: u8,
    /// How many these are.
    read: u8,
}

impl Transactions {
    /// A start at the tick `at`, the first or a repeated one.
    pub(crate) fn start(&mut self, at: i64, sink: &mut Sink<'_>) {
        if self.read == 0 && self.open.as_mut().is_some_and(|call| call.goes_on(at)) {
            return;
        }
        self.mark(Mark::Start, at, sink);
        self.open = Some(Call::new(at));
    }

    /// A stop at the tick `at`.
    pub(crate) fn stop(&mut self, at: i64, sink: &mut Sink<'_>) {
        self.mark(Mark::Stop, at, sink);
    }

    /// Ends the open call where `mark` is.
    fn mark(&mut self, mark: Mark, at: i64, sink: &mut Sink<'_>) {
        let fault = self.open.as_ref().and_then(|call| call.cut_by(mark, self.read));
        self.end(at, fault, sink);
    }

    /// Ends the open call at `at`, with what is wrong with it.
    pub(crate) fn end(&mut self, at: i64, fault: Option<Fault>, sink: &mut Sink<'_>) {
        (self.byte, self.read) = (0, 0);
        let Some(mut call) = self.open.take() else { return };
        if let Some(fault) = fault {
            call.fail(fault);
        }
        call.write(at, sink.base, sink.out);
    }

    /// The clock is not known from `at` on, so bits may be missing: the open call ends.
    pub(crate) fn lose_clock(&mut self, at: i64, sink: &mut Sink<'_>) {
        let fault = self.open.as_ref().map(|call| Fault::UnknownClock { place: call.place() });
        self.end(at, fault, sink);
    }

    /// A bit, known once the clock fell at `at`; `None` for a level that is not known, which ends the call.
    pub(crate) fn bit(&mut self, level: Option<bool>, at: i64, sink: &mut Sink<'_>) {
        let Some(call) = &self.open else { return };
        let Some(level) = level else {
            let fault = Fault::UnknownBit { place: call.place(), read: self.read };
            self.end(at, Some(fault), sink);
            return;
        };
        if self.read < BYTE_BITS {
            self.byte = (self.byte << 1) | u8::from(level);
            self.read += 1;
            return;
        }
        let byte = core::mem::take(&mut self.byte);
        self.read = 0;
        self.take(byte, !level, sink);
    }

    /// Takes a byte with its acknowledge.
    fn take(&mut self, byte: u8, is_acknowledged: bool, sink: &mut Sink<'_>) {
        let Some(call) = &mut self.open else { return };
        match call.next {
            Next::Data => call.data(byte, is_acknowledged),
            Next::LowAddress { upper, is_refused } => {
                let chip = I2cAddress::ten((upper << 8) | u16::from(byte));
                self.address(
                    Addressed {
                        chip,
                        is_read: false,
                        is_acknowledged: is_acknowledged && !is_refused,
                    },
                    sink,
                );
            }
            Next::Address => {
                let is_read = byte & 1 == 1;
                if byte & TEN_BIT_MASK != TEN_BIT {
                    let chip = I2cAddress::seven(byte >> 1);
                    self.address(Addressed { chip, is_read, is_acknowledged }, sink);
                    return;
                }
                let upper = u16::from((byte >> 1) & 0b11);
                if !is_read {
                    call.next = Next::LowAddress { upper, is_refused: !is_acknowledged };
                    return;
                }
                // a read names the upper half only: it is the chip that the part before wrote to
                let chip = call.chip().filter(|chip| matches!(chip, I2cAddress::Ten(ten) if ten.value() >> 8 == upper));
                self.address(Addressed { chip, is_read, is_acknowledged }, sink);
                if let (None, Some(call)) = (chip, &mut self.open) {
                    call.fail(Fault::ReadOfHalf);
                }
            }
        }
    }

    /// The part the bus is in has its address. One for another chip than the parts before is a call of its own.
    fn address(&mut self, addressed: Addressed, sink: &mut Sink<'_>) {
        let Some(call) = &self.open else { return };
        if call.chip().is_some() && call.chip() != addressed.chip {
            let begins = call.part_start;
            self.end(begins, None, sink);
            self.open = Some(Call::new(begins));
        }
        if let Some(call) = &mut self.open {
            call.address(addressed);
        }
    }
}

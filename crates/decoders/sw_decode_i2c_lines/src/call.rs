//! A call in the making: its chip, its parts, and the item it is written as.

use crate::TRANSACTIONS;
use crate::fault::{Byte, Fault, Mark, Place};
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;
use sw_decode_api::{Output, Span};
use sw_items::i2c::{I2cCall, I2cOutcome, I2cPart, PART_BYTES_MAX, PARTS_MAX};
use sw_lines::TimeBase;
use ww_api::prelude::*;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// Longest item in bytes: the parts full of data, and what stands around them.
const ITEM_MAX: usize = PARTS_MAX * (PART_BYTES_MAX + 16) + 256;

/// What the next byte on the bus is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    Address,
    /// The lower half of a 10-bit address after its two upper bits, whose byte may have been refused.
    LowAddress {
        upper: u16,
        is_refused: bool,
    },
    Data,
}

/// What went one way between two starts.
#[derive(Debug, Clone)]
struct Part {
    is_read: bool,
    data: Vec<u8>,
}

impl Part {
    fn item(&self) -> I2cPart<'_> {
        let data = MaxLen::new_unchecked(RefVec::new_bytes(&self.data));
        if self.is_read {
            let len = u16::try_from(self.data.len()).expect("a part keeps at most PART_BYTES_MAX bytes");
            I2cPart::Read { len: Bytes::new(len), data }
        } else {
            I2cPart::Write { data }
        }
    }
}

/// What the address of a part said.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Addressed {
    /// `None` when it does not tell the chip.
    pub(crate) chip: Option<I2cAddress>,
    pub(crate) is_read: bool,
    pub(crate) is_acknowledged: bool,
}

/// A byte that nobody acknowledged, as [I2cOutcome::Nack] counts it.
#[derive(Debug, Clone, Copy)]
struct Refused {
    part: u8,
    byte: u16,
}

/// A call in the making, its times as ticks.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    start: i64,
    /// `None` until it was read, and where it cannot be known.
    chip: Option<I2cAddress>,
    parts: Vec<Part>,
    /// The part the bus is in, from 0; its bytes are kept once it has an address.
    part: usize,
    /// Where that part begins.
    pub(crate) part_start: i64,
    pub(crate) next: Next,
    /// The bytes of data of that part so far, those left out too.
    sent: u16,
    refused: Option<Refused>,
    /// The first thing that went wrong.
    fault: Option<Fault>,
}

impl Call {
    /// One that begins at `start`.
    pub(crate) fn new(start: i64) -> Self {
        Self {
            start,
            chip: None,
            parts: Vec::new(),
            part: 0,
            part_start: start,
            next: Next::Address,
            sent: 0,
            refused: None,
            fault: None,
        }
    }

    pub(crate) fn chip(&self) -> Option<I2cAddress> {
        self.chip
    }

    /// The byte the bus is in.
    pub(crate) fn place(&self) -> Place {
        let byte = match self.next {
            Next::Address => Byte::Address,
            Next::LowAddress { .. } => Byte::LowAddress,
            Next::Data => Byte::Data(self.sent.saturating_add(1)),
        };
        Place { part: self.part, byte }
    }

    /// Notes what went wrong; the first of it is told.
    pub(crate) fn fail(&mut self, fault: Fault) {
        self.fault.get_or_insert(fault);
    }

    /// What is wrong with it when `mark` comes now, `read` bits into a byte.
    pub(crate) fn cut_by(&self, mark: Mark, read: u8) -> Option<Fault> {
        if read > 0 {
            return Some(Fault::Cut { mark, place: self.place(), read });
        }
        match self.next {
            Next::Address if self.chip.is_none() => Some(Fault::NoAddress { mark }),
            Next::LowAddress { is_refused, .. } => Some(Fault::HalfAddress { is_refused }),
            Next::Address | Next::Data => None,
        }
    }

    /// Whether the start at `at` begins its next part. It does not where this one says already how it ended.
    pub(crate) fn goes_on(&mut self, at: i64) -> bool {
        let is_open = self.next == Next::Data && self.chip.is_some() && self.refused.is_none();
        if is_open {
            self.part = self.part.saturating_add(1);
            (self.part_start, self.next, self.sent) = (at, Next::Address, 0);
        }
        is_open
    }

    /// The part the bus is in has its address.
    pub(crate) fn address(&mut self, addressed: Addressed) {
        (self.chip, self.next) = (addressed.chip, Next::Data);
        if self.parts.len() >= PARTS_MAX {
            self.fail(Fault::ManyParts);
            return;
        }
        self.parts.push(Part { is_read: addressed.is_read, data: Vec::new() });
        if !addressed.is_acknowledged {
            self.refuse(0);
        }
    }

    /// Takes the next byte of data.
    pub(crate) fn data(&mut self, byte: u8, is_acknowledged: bool) {
        self.sent = self.sent.saturating_add(1);
        // a part past the last one an item holds is not among them
        let Some(part) = self.parts.get_mut(self.part) else { return };
        if part.data.len() >= PART_BYTES_MAX {
            let part = self.part;
            self.fail(Fault::LongPart { part });
            return;
        }
        part.data.push(byte);
        // the controller does not acknowledge the last byte it reads, which is no error
        if !is_acknowledged && !part.is_read {
            self.refuse(self.sent);
        }
    }

    fn refuse(&mut self, byte: u16) {
        if let Ok(part) = u8::try_from(self.part) {
            self.refused.get_or_insert(Refused { part, byte });
        }
    }

    /// What is said of it when it failed.
    fn error(&self) -> Option<String> {
        let fault = self.fault?;
        Some(match self.chip {
            Some(_) => fault.to_string(),
            None => format!("{fault}; the address is not known"),
        })
    }

    /// Writes it, ended at the tick `end`.
    pub(crate) fn write(&self, end: i64, base: &TimeBase, out: &mut dyn Output) {
        let parts: Vec<I2cPart<'_>> = self.parts.iter().map(Part::item).collect();
        let error = self.error();
        let outcome = match (&error, self.refused) {
            (Some(error), _) => I2cOutcome::Failed { error: MaxLen::new_unchecked(error.as_str()) },
            (None, Some(refused)) => I2cOutcome::Nack { part: refused.part, byte: Some(refused.byte) },
            (None, None) => I2cOutcome::Done,
        };
        let (start, end) = (base.at(self.start), base.at(end.max(self.start)));
        let call = I2cCall {
            start,
            end,
            // the item has no place for an address that is not known, so the error says it
            addr: self.chip.unwrap_or_else(|| I2cAddress::seven(0).expect("0 is a 7-bit address")),
            parts: MaxLen::new_unchecked(RefVec::Slice { slice: &parts }),
            outcome,
        };
        let mut buffer = vec![0; ITEM_MAX];
        let item = call.to_ww_bytes(&mut buffer).expect("the buffer holds the longest call");
        out.put(&TRANSACTIONS.name, Span { start, end }, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::i2c::ERROR_TEXT_MAX;

    #[test]
    fn every_error_fits_an_item() {
        for byte in [Byte::Address, Byte::LowAddress, Byte::Data(u16::MAX)] {
            let place = Place { part: usize::MAX, byte };
            let mark = Mark::Start;
            for fault in [
                Fault::UnknownBit { place, read: 8 },
                Fault::UnknownClock { place },
                Fault::Cut { mark, place, read: 8 },
                Fault::NoAddress { mark },
                Fault::HalfAddress { is_refused: true },
                Fault::ReadOfHalf,
                Fault::LongPart { part: usize::MAX },
                Fault::ManyParts,
                Fault::Gap,
                Fault::End,
            ] {
                let mut call = Call::new(0);
                call.fail(fault);
                let error = call.error().expect("it failed");
                assert!(error.len() <= ERROR_TEXT_MAX, "{} bytes: {error}", error.len());
            }
        }
    }
}

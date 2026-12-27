//! One read of a range, from the click to its last answer: a transaction at a time, so a request of another piece of
//! the tile never waits behind a long range.

use super::cells::{Cells, Stretch};
use crate::bus::{Answered, Ticket, TileBus};
use crate::rows::{Kind, bounded, reply_text};
use std::collections::VecDeque;
use sw_api::sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_i2c::Reply;
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_regmap::RegisterWidth;
use ww_api::prelude::MaxLen;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// The longest read of a bus that does not tell what it can do.
const LONGEST_UNTOLD: Bytes<u16> = Bytes::new(32);

/// A read of a range of one chip that is not over.
#[derive(Debug)]
pub(crate) struct Reading {
    /// The 7-bit address of the chip.
    chip: u8,
    range: Stretch,
    /// What was not asked for yet.
    rest: VecDeque<Stretch>,
    asked: Asked,
}

/// What it waits for.
#[derive(Debug)]
enum Asked {
    /// What the bus can do, to know how much one transaction reads.
    Abilities(Ticket),
    /// The bytes of this piece.
    Piece(Ticket, Stretch),
}

impl Reading {
    /// Starts to read `range` of the chip at `chip`.
    ///
    /// # Errors
    ///
    /// Why the bus was not asked.
    pub(crate) fn start(bus: &mut TileBus, chip: u8, range: Stretch, width: RegisterWidth) -> Result<Self, String> {
        let Some(longest) = longest(bus) else {
            let ticket = bus.ask(BusRequest::Capabilities).map_err(|why| why.to_string())?;
            let asked = Asked::Abilities(ticket);
            return Ok(Self { chip, range, rest: VecDeque::new(), asked });
        };
        let mut rest = range.pieces(width, longest);
        // a range has at least one register
        let first = rest.pop_front().unwrap_or(range);
        let asked = ask(bus, chip, first, width)?;
        Ok(Self { chip, range, rest, asked })
    }

    /// The 7-bit address of the chip it reads.
    pub(crate) const fn chip(&self) -> u8 {
        self.chip
    }

    /// Takes the answer of this frame into `cells` and asks for the next piece; `None` once it is over.
    pub(crate) fn follow(mut self, bus: &mut TileBus, cells: &mut Cells) -> Option<Self> {
        match self.asked {
            Asked::Abilities(ticket) => {
                if bus.answer(ticket).is_none() {
                    return Some(self);
                }
                self.rest = self.range.pieces(cells.width(), longest(bus).unwrap_or(LONGEST_UNTOLD));
            }
            Asked::Piece(ticket, piece) => {
                let Some(answered) = bus.answer(ticket) else { return Some(self) };
                match bytes_of(answered) {
                    Ok(data) => cells.take(piece, &data),
                    Err(why) => cells.fail(piece, &why),
                }
            }
        }
        let next = self.rest.pop_front()?;
        // a bus that went off or got stuck answers every other piece the same
        let asked = match bus.state().why_not() {
            Some(why) => Err(why),
            None => ask(bus, self.chip, next, cells.width()),
        };
        match asked {
            Ok(asked) => {
                self.asked = asked;
                Some(self)
            }
            Err(why) => {
                for piece in std::iter::once(next).chain(self.rest) {
                    cells.fail(piece, &why);
                }
                None
            }
        }
    }

    /// Ends it before its time: what waits is taken back, and an answer on its way is not looked at any more.
    pub(crate) fn stop(self, bus: &mut TileBus) {
        let (Asked::Abilities(ticket) | Asked::Piece(ticket, _)) = self.asked;
        bus.take_back(ticket);
    }
}

/// The most bytes one read of `bus` brings; `None` before the bus told.
fn longest(bus: &TileBus) -> Option<Bytes<u16>> {
    bus.capabilities().map(|told| Bytes::new(told.max_read_len.get()))
}

/// Asks the chip at `chip` for the registers of `piece`: their address written, then their bytes read.
fn ask(bus: &mut TileBus, chip: u8, piece: Stretch, width: RegisterWidth) -> Result<Asked, String> {
    let request = request(chip, piece, width)?;
    let ticket = bus.ask(request).map_err(|why| why.to_string())?;
    Ok(Asked::Piece(ticket, piece))
}

fn request(chip: u8, piece: Stretch, width: RegisterWidth) -> Result<BusRequest, String> {
    let pointer = u8::try_from(piece.first).map_err(|e| format!("the register: {e}"))?;
    let wanted = u16::try_from(piece.bytes(width)).map_err(|e| format!("the length: {e}"))?;
    let kind = I2cTransactionKindOwned::WriteRead { write: bounded(vec![pointer])?, len: Bytes::new(wanted) };
    Ok(BusRequest::Send(I2cTransactionOwned {
        name: MaxLen::default(),
        addr: I2cAddress::seven(chip).ok_or_else(|| format!("0x{chip:02X} is no 7-bit address"))?,
        kind,
    }))
}

/// The bytes the chip sent, or why there are none.
fn bytes_of(answered: &Answered) -> Result<Vec<u8>, String> {
    match &answered.answer {
        Ok(BusAnswer::Reply(Reply::Done(data))) => Ok(data.clone()),
        Ok(BusAnswer::Reply(refused)) => Err(reply_text(refused, Kind::WriteRead)),
        Ok(BusAnswer::Refused(why)) => Err(why.to_string()),
        Ok(_) => Err("the bus answered something else".to_owned()),
        Err(refusal) => Err(refusal.text.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_is_one_read_from_its_first_register() {
        let sent = |piece, width| match request(0x68, piece, width) {
            Ok(BusRequest::Send(I2cTransactionOwned {
                addr, kind: I2cTransactionKindOwned::WriteRead { write, len }, ..
            })) => (addr, write.to_vec(), len.get()),
            other => panic!("{other:?}"),
        };
        let chip = I2cAddress::seven(0x68).expect("7-bit");
        assert_eq!(sent(Stretch { first: 0x3b, last: 0x48 }, RegisterWidth::One), (chip, vec![0x3b], 14));
        assert_eq!(sent(Stretch::one(0xff), RegisterWidth::Two), (chip, vec![0xff], 2));
        assert!(request(0x80, Stretch::one(0), RegisterWidth::One).is_err());
    }
}

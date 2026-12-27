//! The check of one chip: it is asked what its map says, and only an answer that fits makes it "checked".

use crate::bus::{Answered, Ticket, TileBus};
use crate::rows::{Kind, bounded, reply_text};
use sw_api::sw_library_api::{ChipCheckOwned, I2cTransactionKindOwned, I2cTransactionOwned, RegmapInfoOwned};
use sw_i2c::Reply;
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_regmap::{ChipCheck, ExpectedByte};
use ww_api::prelude::MaxLen;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// What a check does, in its tooltip.
const CHECK_WRITES: &str = "It can write to the chip, and another chip at this address may take that for something else. \
                            When the answer fits, the chip gets this register map unless it has one.";

/// A check of the chip at one address.
#[derive(Debug)]
pub(super) struct Check {
    /// The map that says how the chip is told.
    pub(super) map: Told,
    pub(super) stage: Stage,
}

/// How far a check is.
#[derive(Debug)]
pub(super) enum Stage {
    /// What asks the chip is on its way.
    Asking(Ticket),
    /// The read of its answer is on its way.
    Reading(Ticket),
    /// The answer fits.
    Met,
    /// It does not, or there is none: this came back.
    Failed(String),
}

/// A map that says how its chip is told from another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) id: String,
    pub(super) chip: String,
    pub(super) check: ChipCheck,
}

impl Check {
    /// Starts a check with `map` of the chip at `address`.
    pub(super) fn start(bus: &mut TileBus, address: u8, map: Told) -> Self {
        let stage = ask(bus, address, &map.check);
        Self { map, stage }
    }

    /// Whether its answer is still to come.
    pub(super) const fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Asking(_) | Stage::Reading(_))
    }

    /// Takes the answer of this frame, and sends the read once the question was taken; whether the chip fits by it.
    pub(super) fn follow(&mut self, bus: &mut TileBus, address: u8) -> bool {
        let (ticket, is_read) = match self.stage {
            Stage::Asking(ticket) => (ticket, false),
            Stage::Reading(ticket) => (ticket, true),
            Stage::Met | Stage::Failed(_) => return false,
        };
        let Some(answer) = bus.answer(ticket).map(came_back) else {
            return false;
        };
        let check = &self.map.check;
        self.stage = match answer {
            Err(why) => Stage::Failed(why),
            Ok(_) if !is_read => read(bus, address, check),
            Ok(bytes) if check.is_met(&bytes) => Stage::Met,
            Ok(bytes) => Stage::Failed(format!("{} came back, not {}", spaced(&bytes), expected(check))),
        };
        matches!(self.stage, Stage::Met)
    }
}

/// The maps that say how a chip at `address` is told: the one chosen for it, else each of a chip that may be there.
///
/// # Errors
///
/// Why there is none to check with.
pub(super) fn told(bus: &mut TileBus, address: u8) -> Result<Vec<Told>, String> {
    let chosen = bus.file().and_then(|file| file.chip(address)?.map.clone());
    let usual = match (&chosen, bus.chips_at(address)) {
        (Some(_), _) => Vec::new(),
        (None, None) => return Err("The chips of this address are looked up".to_owned()),
        (None, Some(chips)) => chips?.into_iter().filter_map(|chip| chip.map).collect(),
    };
    let fits = |map: &&RegmapInfoOwned| match &chosen {
        Some(id) => map.id.as_str() == id,
        None => map.address == Some(address) || usual.iter().any(|id| id.as_str() == map.id.as_str()),
    };
    let maps = bus.maps().map_err(|why| format!("The register maps cannot be listed: {why}"))?;
    let told = maps.iter().filter(fits).filter_map(|map| {
        let check = map.check.as_ref().map(check_of).filter(|check| !check.expect.is_empty())?;
        Some(Told { id: map.id.to_string(), chip: map.chip.to_string(), check })
    });
    Ok(told.collect())
}

/// A check as the library tells it.
fn check_of(told: &ChipCheckOwned) -> ChipCheck {
    let expect = told.expect.iter().zip(told.mask.iter());
    ChipCheck {
        ask: told.ask.to_vec(),
        from: told.from.to_vec(),
        expect: expect.map(|(&value, &mask)| ExpectedByte { mask, value }).collect(),
    }
}

/// What a check with `map` does, byte for byte.
pub(super) fn about_check(map: &Told) -> String {
    let ChipCheck { ask, from, .. } = &map.check;
    let asks = if ask.is_empty() {
        String::new()
    } else {
        format!("writes {}, then ", spaced(ask))
    };
    let reads = if from.is_empty() {
        "reads".to_owned()
    } else {
        format!("writes {} and reads", spaced(from))
    };
    let expected = expected(&map.check);
    format!("Asks whether it is a {}: {asks}{reads} {expected} if it is. {CHECK_WRITES}", map.chip)
}

/// Sends the question of `check` to the chip at `address`, or its read where nothing is asked first.
fn ask(bus: &mut TileBus, address: u8, check: &ChipCheck) -> Stage {
    if check.ask.is_empty() {
        return read(bus, address, check);
    }
    let write = bounded(check.ask.clone()).map(|data| I2cTransactionKindOwned::Write { data });
    sent(bus, address, write, Stage::Asking)
}

/// Sends the read of the answer to `check`.
fn read(bus: &mut TileBus, address: u8, check: &ChipCheck) -> Stage {
    let len = Bytes::new(check.expect.len() as u16);
    let read = if check.from.is_empty() {
        Ok(I2cTransactionKindOwned::Read { len })
    } else {
        bounded(check.from.clone()).map(|write| I2cTransactionKindOwned::WriteRead { write, len })
    };
    sent(bus, address, read, Stage::Reading)
}

/// Sends `kind` to the chip at `address`: the `stage` it is in then, or why it was not sent.
fn sent(bus: &mut TileBus, address: u8, kind: Result<I2cTransactionKindOwned, String>, stage: fn(Ticket) -> Stage) -> Stage {
    let ticket = kind.and_then(|kind| {
        let addr = I2cAddress::seven(address).ok_or("no 7-bit address")?;
        let send = BusRequest::Send(I2cTransactionOwned { name: MaxLen::default(), addr, kind });
        bus.ask(send).map_err(|why| why.to_string())
    });
    match ticket {
        Ok(ticket) => stage(ticket),
        Err(why) => Stage::Failed(format!("not sent: {why}")),
    }
}

/// The bytes a chip answered, or why there are none.
fn came_back(answered: &Answered) -> Result<Vec<u8>, String> {
    match &answered.answer {
        Ok(BusAnswer::Reply(Reply::Done(bytes))) => Ok(bytes.clone()),
        Ok(BusAnswer::Reply(reply)) => Err(reply_text(reply, Kind::WriteRead)),
        Ok(BusAnswer::Refused(error)) => Err(error.to_string()),
        Ok(_) => Err("the bus gave another answer".to_owned()),
        Err(refusal) => Err(refusal.text.clone()),
    }
}

/// `bytes` in hex with spaces between them.
fn spaced(bytes: &[u8]) -> String {
    let all: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    if all.is_empty() { "no byte".to_owned() } else { all.join(" ") }
}

/// What `check` waits for: the bytes in hex, one of which only some bits count with those bits behind it.
fn expected(check: &ChipCheck) -> String {
    let byte = |byte: &ExpectedByte| match byte.mask {
        0xff => format!("{:02x}", byte.value),
        mask => format!("{:02x} (bits {mask:02x})", byte.value & mask),
    };
    check.expect.iter().map(byte).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_check_waits_for_names_the_bits_that_count() {
        let expect = vec![ExpectedByte { mask: 0xff, value: 0x95 }, ExpectedByte { mask: 0xf0, value: 0x76 }];
        let check = ChipCheck { ask: vec![0x3e, 0x01, 0x00], from: vec![0x40], expect };
        assert_eq!(expected(&check), "95 70 (bits f0)");
        let map = Told { id: "x".to_owned(), chip: "X".to_owned(), check };
        assert!(about_check(&map).contains("writes 3e 01 00, then writes 40 and reads 95 70 (bits f0) if it is"));
    }

    #[test]
    fn bytes_that_came_back_are_told_in_hex() {
        assert_eq!(spaced(&[0x00, 0xff]), "00 ff");
        assert_eq!(spaced(&[]), "no byte");
    }
}

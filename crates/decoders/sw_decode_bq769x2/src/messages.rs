//! The decoder at work: what the calls to the chip read and wrote.

use crate::access::Access;
use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sw_decode_api::{Decoder, Input, NotAnItem, Output, Span};
use sw_items::i2c::{I2cCall, I2cOutcome, I2cPart};
use sw_items::registers::{Direction, Space};
use sw_regmap::{Access as Allowed, BQ769X2, Command, Register};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_i2c::I2cAddress;
use ww_si::Count;
use ww_si::units::Item;

/// Control Status: written, it takes a subcommand's number as [COMMAND] does (section 6.1 of the manual, page 53).
const CONTROL: u8 = 0x00;
/// The register after Control Status.
const AFTER_CONTROL: u8 = 0x02;
/// What Control Status reads once after it was written.
const CONTROL_WRITTEN: u16 = 0xffa5;
/// The first of the two registers a subcommand's number is written to.
const COMMAND: u8 = 0x3e;
/// The first of the 32 registers a subcommand's data goes through.
const BUFFER: u8 = 0x40;
/// The register of the checksum over the number and the data; the length follows it.
const CHECK: u8 = 0x60;
/// The first register after the length.
const AFTER_CHECK: u8 = 0x62;
/// How many bytes the checksum and the length take.
const CHECK_BYTES: usize = 2;
/// Most bytes a subcommand's data takes: the registers from [BUFFER] to [CHECK].
const BUFFER_MAX: usize = 32;
/// How much longer the length is than the data: the number, the checksum and the length itself.
const LENGTH_EXTRA: usize = 4;
/// What the registers of a subcommand's number read while the chip still works on it.
const UNFINISHED: u16 = 0xffff;

/// The decoder: what the chip's registers point at, as far as the bus showed it.
#[derive(Default)]
pub(crate) struct Messages {
    /// The register the next access starts at; none when it is not known.
    pointer: Option<u8>,
    /// The lower byte of a subcommand's number, when only that was written so far.
    low: Option<u8>,
    /// The subcommand last sent.
    command: Option<u16>,
    /// The subcommand's data as last seen, from its first byte on; at most [BUFFER_MAX].
    data: Vec<u8>,
}

/// What a register address belongs to.
enum Place {
    /// The number of a subcommand.
    Command,
    /// The data of a subcommand.
    Buffer,
    /// The checksum and the length of a subcommand's data.
    Check,
    /// A register of the map, at its first byte.
    Register(&'static Register),
    /// Nothing the map knows.
    Unknown,
}

/// What `address` belongs to when it is accessed in `direction`, and how many bytes from it on do.
fn place(direction: Direction, address: u8) -> (Place, usize) {
    let up_to = |end: u8| usize::from(end.saturating_sub(address));
    if direction == Direction::Write && address < AFTER_CONTROL {
        (Place::Command, up_to(AFTER_CONTROL))
    } else if (COMMAND..BUFFER).contains(&address) {
        (Place::Command, up_to(BUFFER))
    } else if (BUFFER..CHECK).contains(&address) {
        (Place::Buffer, up_to(CHECK))
    } else if (CHECK..AFTER_CHECK).contains(&address) {
        (Place::Check, up_to(AFTER_CHECK))
    } else if let Some(register) = BQ769X2.register(address) {
        (Place::Register(register), register.width.takes())
    } else {
        let more = (address..=u8::MAX).skip(1).take_while(|next| *next != COMMAND && BQ769X2.register(*next).is_none());
        (Place::Unknown, more.count().saturating_add(1))
    }
}

/// The checksum the chip expects for `command` with `data`: their sum, inverted (section 3.1, page 13).
fn checksum(command: u16, data: &[u8]) -> u8 {
    let bytes = command.to_le_bytes();
    !bytes.iter().chain(data).fold(0u8, |sum, byte| sum.wrapping_add(*byte))
}

impl Decoder for Messages {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let Ok(call) = I2cCall::from_ww_bytes(input.item) else {
            return Err(NotAnItem);
        };
        let parts: Result<Vec<I2cPart<'_>>, _> = call.parts.iter().collect();
        let Ok(parts) = parts else { return Err(NotAnItem) };
        if I2cAddress::seven(BQ769X2.address) != Some(call.addr) {
            return Ok(());
        }
        match &call.outcome {
            I2cOutcome::Done => {
                for part in &parts {
                    self.part(part, input.span, out);
                }
            }
            I2cOutcome::Nack { byte, .. } => self.failed(&parts, refusal(*byte), input.span, out),
            I2cOutcome::Failed { error } => self.failed(&parts, (**error).to_owned(), input.span, out),
            I2cOutcome::Unknown(_) => self.failed(&parts, "how the call ended is not known".to_owned(), input.span, out),
        }
        Ok(())
    }

    fn gap(&mut self, _port: &'static str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {
        *self = Self::default();
    }

    // every item is written with the call that made it
    fn finish(&mut self, _out: &mut dyn Output) {}
}

/// What a missing acknowledge means; `byte` counts within the part, the address first.
fn refusal(byte: Option<u16>) -> String {
    match byte {
        None => "the chip did not acknowledge".to_owned(),
        Some(0) => "the chip did not answer".to_owned(),
        Some(nth) => format!("the chip refused byte {nth}"),
    }
}

impl Messages {
    /// Writes what one part of a call that went well moved.
    fn part(&mut self, part: &I2cPart<'_>, span: Span, out: &mut dyn Output) {
        match part {
            I2cPart::Write { data } => {
                if let Some((address, data)) = data.as_slice().split_first() {
                    self.moved(Direction::Write, *address, data, span, out);
                }
            }
            I2cPart::Read { data, .. } => match self.pointer {
                Some(address) => self.moved(Direction::Read, address, data.as_slice(), span, out),
                None if data.is_empty() => {}
                None => nowhere(data.as_slice()).put(span, out),
            },
            I2cPart::Unknown(_) => *self = Self::default(),
        }
    }

    /// Writes an item for each register that `data`, moved from `address` on, went through.
    fn moved(&mut self, direction: Direction, mut address: u8, data: &[u8], span: Span, out: &mut dyn Output) {
        let mut rest = data;
        while !rest.is_empty() {
            let (place, room) = place(direction, address);
            let (here, after) = rest.split_at_checked(room).unwrap_or((rest, &[]));
            self.access(direction, &place, address, here).put(span, out);
            address = here.iter().fold(address, |next, _| next.wrapping_add(1));
            rest = after;
        }
        self.pointer = Some(address);
    }

    /// The access that moved `data`, all of it within `place`, from `address` on.
    fn access<'a>(&mut self, direction: Direction, place: &Place, address: u8, data: &'a [u8]) -> Access<'a> {
        match place {
            Place::Command => self.number(direction, address, data),
            Place::Buffer => self.buffer(direction, address, data),
            Place::Check => self.check(direction, address, data),
            Place::Register(register) => Access {
                name: Some(register.name),
                text: register.from_bus(data).map(|raw| said(register, direction, raw)),
                ..plain(direction, address, data)
            },
            Place::Unknown => plain(direction, address, data),
        }
    }

    /// The registers of a subcommand's number: writing them sends it, reading them tells whether it is done.
    fn number<'a>(&mut self, direction: Direction, address: u8, data: &'a [u8]) -> Access<'a> {
        let is_low = matches!(address, CONTROL | COMMAND);
        let before = self.low.take();
        let writes = direction == Direction::Write;
        let number = match (data, before) {
            (&[low, high], _) => Some(u16::from_le_bytes([low, high])),
            (&[high], Some(low)) if writes && !is_low => Some(u16::from_le_bytes([low, high])),
            _ => None,
        };
        let Some(number) = number else {
            if writes {
                self.low = data.first().copied().filter(|_| is_low);
                self.open(None);
            }
            return plain(direction, address, data);
        };
        if !writes && number == UNFINISHED {
            let text = Some("not finished yet".to_owned());
            return Access { text, ..command(direction, self.command) };
        }
        if writes || self.command != Some(number) {
            self.open(Some(number));
        }
        let text = (!writes).then(|| "finished".to_owned());
        Access { text, ..command(direction, Some(number)) }
    }

    /// The data of the subcommand last sent.
    fn buffer<'a>(&mut self, direction: Direction, address: u8, data: &'a [u8]) -> Access<'a> {
        let offset = usize::from(address.saturating_sub(BUFFER));
        if offset <= self.data.len() {
            self.data.truncate(offset);
            self.data.extend(data.iter().take(BUFFER_MAX));
        } else {
            self.data.clear();
        }
        if self.command.is_none() {
            return plain(direction, address, data);
        }
        let text = (offset > 0).then(|| format!("from byte {offset} on"));
        Access { data, text, ..command(direction, self.command) }
    }

    /// The checksum and the length of the subcommand's data.
    fn check<'a>(&mut self, direction: Direction, address: u8, data: &'a [u8]) -> Access<'a> {
        let (text, problem) = match data {
            &[sum, length] => match self.verdict(direction, sum, usize::from(length)) {
                Ok(text) => (Some(text.to_owned()), None),
                Err(problem) => (None, Some(problem)),
            },
            _ => (None, None),
        };
        if direction == Direction::Read && data.len() == CHECK_BYTES {
            // read together, they can make the chip load the block after this one (section 3.1, page 14)
            self.open(None);
        }
        Access {
            name: Some("Checksum and length"),
            text,
            problem,
            ..plain(direction, address, data)
        }
    }

    /// What the checksum `sum` and the length `length` say of the data seen, or what is wrong with them.
    fn verdict(&self, direction: Direction, sum: u8, length: usize) -> Result<&'static str, String> {
        let Some(size) = length.checked_sub(LENGTH_EXTRA).filter(|size| *size <= BUFFER_MAX) else {
            return match direction {
                Direction::Write => Err(format!("a length of {length} is not between 4 and 36")),
                _ => Ok("no data"),
            };
        };
        let (Some(command), Some(data)) = (self.command, self.data.get(..size)) else {
            return Ok("not checked: its data was not seen");
        };
        let right = checksum(command, data);
        if sum == right {
            Ok("right")
        } else {
            Err(format!("the checksum is 0x{sum:02x}, not 0x{right:02x}"))
        }
    }

    /// Takes `number` as the subcommand sent, none of its data seen yet.
    fn open(&mut self, number: Option<u16>) {
        self.command = number;
        self.data.clear();
    }

    /// Writes the item of a call that failed, and forgets where the chip stands: how far the call came is not known.
    fn failed(&mut self, parts: &[I2cPart<'_>], problem: String, span: Span, out: &mut dyn Output) {
        let reads = parts.iter().any(|part| matches!(part, I2cPart::Read { .. }));
        let direction = if reads { Direction::Read } else { Direction::Write };
        let written = parts.iter().find_map(|part| match part {
            I2cPart::Write { data } => Some(data.as_slice()),
            _ => None,
        });
        let access = match (written, self.pointer) {
            (Some(&[CONTROL | COMMAND, low, high, ..]), _) => command(direction, Some(u16::from_le_bytes([low, high]))),
            (Some(&[address, ..]), _) | (_, Some(address)) => Access {
                name: BQ769X2.register(address).map(|register| register.name),
                ..plain(direction, address, &[])
            },
            _ => Access { address: None, ..plain(direction, 0, &[]) },
        };
        Access { problem: Some(problem), ..access }.put(span, out);
        *self = Self::default();
    }
}

/// The value `raw` in words, as it went over the bus.
fn said(register: &Register, direction: Direction, raw: u16) -> String {
    if register.address == CONTROL && raw == CONTROL_WRITTEN {
        return "answers the write before".to_owned();
    }
    let text = register.text(raw);
    if direction == Direction::Write && register.access == Allowed::ClearBits && raw != 0 {
        format!("clears {text}")
    } else {
        text
    }
}

/// An access of the register at `address` that the map has nothing to say of.
fn plain(direction: Direction, address: u8, data: &[u8]) -> Access<'_> {
    Access {
        direction,
        space: Space::Register,
        address: Some(u16::from(address)),
        name: None,
        data,
        text: None,
        problem: None,
    }
}

/// An access of the subcommand `number`, none when it was not seen, without data.
fn command(direction: Direction, number: Option<u16>) -> Access<'static> {
    let known: Option<&Command> = number.and_then(|number| BQ769X2.command(number));
    Access {
        direction,
        space: Space::Command,
        address: number,
        name: known.map(|command| command.name),
        data: &[],
        text: None,
        problem: None,
    }
}

/// A read whose register the bus did not show.
fn nowhere(data: &[u8]) -> Access<'_> {
    Access {
        address: None,
        problem: Some("which register it read is not known: its address was sent before".to_owned()),
        ..plain(Direction::Read, 0, data)
    }
}

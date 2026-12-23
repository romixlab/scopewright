//! What a register map is made of.

use alloc::vec::Vec;

/// The registers and commands of a chip, or of a family of chips that share them.
#[derive(Debug)]
pub struct RegisterMap {
    /// Its id: "bq769x2".
    pub id: &'static str,
    /// The chip as its maker names it.
    pub chip: &'static str,
    /// What the chip does and which parts the map fits.
    pub description: &'static str,
    /// The 7-bit I2C address the chip leaves the factory with.
    pub address: u8,
    /// The registers, by rising address; none overlaps the next.
    pub registers: &'static [Register],
    /// The groups a list of the registers shows them in; each register is in one.
    pub groups: &'static [Group],
    /// The commands the chip takes by number, by rising number.
    pub commands: &'static [Command],
}

impl RegisterMap {
    /// The register that starts at `address`.
    pub fn register(&self, address: u8) -> Option<&'static Register> {
        let registers = self.registers;
        registers.iter().find(|register| register.address == address)
    }

    /// The registers of `group`, by rising address.
    pub fn registers_of(&self, group: &'static Group) -> impl Iterator<Item = &'static Register> {
        let registers = self.registers;
        registers.iter().filter(move |register| group.holds(register))
    }

    /// The command of the number `number`.
    pub fn command(&self, number: u16) -> Option<&'static Command> {
        let commands = self.commands;
        commands.iter().find(|command| command.number == number)
    }
}

/// Registers that belong together.
#[derive(Debug)]
pub struct Group {
    /// Its name: "Cells".
    pub name: &'static str,
    /// The addresses it covers: the first and the last of each stretch.
    pub stretches: &'static [(u8, u8)],
}

/// A register of a chip.
#[derive(Debug)]
pub struct Register {
    /// Its name, as the chip's manual writes it; no other register of the map has it.
    pub name: &'static str,
    /// The address of its first byte.
    pub address: u8,
    /// How wide it is.
    pub width: Width,
    /// What a host may do with it.
    pub access: Access,
    /// What it holds.
    pub description: &'static str,
    /// How its value reads.
    pub value: Value,
}

/// How wide a register is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// One byte.
    Byte,
    /// Two bytes, the lower one first.
    Word,
}

/// What a host may do with a register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Only read it.
    Read,
    /// Read it, and write the value it then holds.
    ReadWrite,
    /// Read it, and write a 1 to each bit to clear.
    ClearBits,
}

/// How a register's value reads.
#[derive(Debug)]
pub enum Value {
    /// A number.
    Number(Scale),
    /// Bits that each say something of their own, by falling bit.
    Bits(&'static [Field]),
}

/// How a number is made of a register's value: times `times`, plus `plus`, with `decimals` digits after the point.
#[derive(Debug)]
pub struct Scale {
    /// Whether the value is signed, in two's complement.
    pub signed: bool,
    /// What the value is multiplied with.
    pub times: i32,
    /// What is added then.
    pub plus: i32,
    /// How many of the last digits stand after the decimal point.
    pub decimals: u8,
    /// The unit behind the number: "V".
    pub unit: &'static str,
}

/// A field of a register: one bit, or a few side by side.
#[derive(Debug)]
pub struct Field {
    /// Its name, as the chip's manual writes it.
    pub name: &'static str,
    /// Its highest bit, from 0.
    pub high: u8,
    /// Its lowest bit, from 0; `high` for a field of one bit.
    pub low: u8,
    /// What it says.
    pub description: &'static str,
    /// The names of its values, from 0 on; none for a field of one bit.
    pub values: &'static [&'static str],
}

/// A command a chip takes by its number.
#[derive(Debug)]
pub struct Command {
    /// Its number.
    pub number: u16,
    /// Its name, as the chip's manual writes it.
    pub name: &'static str,
    /// What it does, or what the chip answers.
    pub description: &'static str,
}

impl Group {
    /// Whether `register` is one of the group.
    pub fn holds(&self, register: &Register) -> bool {
        self.stretches.iter().any(|(first, last)| (*first..=*last).contains(&register.address))
    }
}

impl Width {
    /// How many bytes, and so addresses, it takes.
    pub const fn takes(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Word => 2,
        }
    }
}

impl Register {
    /// The value the bytes `data` hold, as they came over the bus; `None` when they are more or fewer than the
    /// register is wide.
    pub fn from_bus(&self, data: &[u8]) -> Option<u16> {
        match (self.width, data) {
            (Width::Byte, &[byte]) => Some(u16::from(byte)),
            (Width::Word, &[low, high]) => Some(u16::from_le_bytes([low, high])),
            _ => None,
        }
    }

    /// The bytes that write `raw`, in bus order; the bits a narrower register does not have are cut.
    pub fn to_bus(&self, raw: u16) -> Vec<u8> {
        let bytes = raw.to_le_bytes();
        bytes.into_iter().take(self.width.takes()).collect()
    }

    /// The largest value it holds.
    pub const fn highest(&self) -> u16 {
        match self.width {
            Width::Byte => 0xff,
            Width::Word => u16::MAX,
        }
    }

    /// The bits that mean something, each a 1. The others are reserved: a host writes them as 0.
    pub fn known_bits(&self) -> u16 {
        match self.value {
            Value::Bits(fields) => fields.iter().fold(0, |known, field| known | field.mask()),
            Value::Number(_) => self.highest(),
        }
    }

    /// Its fields; none for a number.
    pub const fn fields(&self) -> &'static [Field] {
        match self.value {
            Value::Bits(fields) => fields,
            Value::Number(_) => &[],
        }
    }
}

impl Field {
    /// The bits of the register it covers, each a 1.
    pub fn mask(&self) -> u16 {
        let above = 15u8.saturating_sub(self.high);
        let from_low = u16::MAX.checked_shl(u32::from(self.low)).unwrap_or(0);
        let to_high = u16::MAX.checked_shr(u32::from(above)).unwrap_or(0);
        from_low & to_high
    }

    /// Its value in the register's value `raw`.
    pub fn of(&self, raw: u16) -> u16 {
        (raw & self.mask()).checked_shr(u32::from(self.low)).unwrap_or(0)
    }

    /// Whether it is one bit.
    pub const fn is_one_bit(&self) -> bool {
        self.high == self.low
    }
}

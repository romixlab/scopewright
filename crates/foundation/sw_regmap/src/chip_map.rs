//! The map of a chip that a file can fill: owned or static texts, registers of one to four bytes in either order.
//!
//! [ChipMap] is what the app works with, wherever a map comes from. The maps in the app are written as a
//! [RegisterMap](crate::RegisterMap), all of it static, and become a [ChipMap] with `From`, which copies no text.
//! A map from outside is held to [ChipMap::check_limits] before it is used.

use crate::map::{self, Access, Width};
use alloc::borrow::Cow;
use alloc::vec::Vec;

/// A text of a map: static in the app's own maps, owned in one from a file.
pub type Text = Cow<'static, str>;

/// The registers of a chip, or of a family of chips that share them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipMap {
    /// Its id: "bq769x2".
    pub id: Text,
    /// The chip as its maker names it.
    pub chip: Text,
    /// What the chip does and which parts the map fits.
    pub description: Text,
    /// The 7-bit I2C address the chip leaves the factory with, where it has one of its own.
    pub address: Option<u8>,
    /// How many bytes name a register on the bus.
    pub register_address: AddressWidth,
    /// What the next register address stands for.
    pub step: AddressStep,
    /// How the chip is told from another at its address.
    pub check: Option<ChipCheck>,
    /// The registers, by rising address; none overlaps the next.
    pub registers: Vec<ChipRegister>,
    /// The groups a list of the registers shows them in.
    pub groups: Vec<RegisterGroup>,
}

/// How many bytes name a register on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AddressWidth {
    /// One byte.
    #[default]
    One,
    /// Two bytes, the higher one first.
    Two,
}

/// What the next register address stands for.
///
/// It also decides how neighbours are read: in one transfer for [AddressStep::Byte], each alone for
/// [AddressStep::Register], since a chip that does not move on by itself would answer with wrong values and no error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AddressStep {
    /// The next byte: a register of two bytes takes two addresses.
    #[default]
    Byte,
    /// The next register, however wide this one is.
    Register,
}

/// A question to the chip whose answer tells it from another chip at the same address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipCheck {
    /// Bytes written to the chip as a transaction of their own first; none for most chips.
    pub ask: Vec<u8>,
    /// The bytes written before the repeated start: the address of the ID register.
    pub from: Vec<u8>,
    /// What must come back, byte by byte.
    pub expect: Vec<ExpectedByte>,
}

/// A byte of the answer to a [ChipCheck].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedByte {
    /// The bits that count, each a 1; a revision stands in the others.
    pub mask: u8,
    /// Their values.
    pub value: u8,
}

/// Registers that belong together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterGroup {
    /// Its name: "Cells".
    pub name: Text,
    /// The addresses it covers: the first and the last of each stretch.
    pub stretches: Vec<(u16, u16)>,
}

/// A register of a chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipRegister {
    /// Its name, as the chip's manual writes it; no other register of the map has it.
    pub name: Text,
    /// The address of its first byte.
    pub address: u16,
    /// How wide it is.
    pub width: RegisterWidth,
    /// Which of its bytes comes first on the bus.
    pub order: ByteOrder,
    /// What a host may do with it.
    pub access: Access,
    /// What it holds.
    pub description: Text,
    /// How its value reads.
    pub value: ChipValue,
}

/// How wide a register is, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterWidth {
    /// One byte.
    One,
    /// Two bytes.
    Two,
    /// Three bytes.
    Three,
    /// Four bytes.
    Four,
}

/// Which byte of a register comes first on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ByteOrder {
    /// The lowest one.
    LowFirst,
    /// The highest one, as most chips send it.
    #[default]
    HighFirst,
}

/// How a register's value reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChipValue {
    /// A number.
    Number(ChipScale),
    /// Bits that each say something of their own, by falling bit.
    Bits(Vec<ChipField>),
}

/// How a number is made of a register's value: times `times`, divided by `divide` and rounded, plus `plus`, with
/// `decimals` digits after the point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipScale {
    /// Whether the value is signed, in two's complement.
    pub signed: bool,
    /// What the value is multiplied with.
    pub times: i32,
    /// What it is divided by then; never 0.
    pub divide: u32,
    /// What is added then.
    pub plus: i32,
    /// How many of the last digits stand after the decimal point.
    pub decimals: u8,
    /// The unit behind the number: "V"; may be empty.
    pub unit: Text,
}

/// A field of a register: one bit, or a few side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipField {
    /// Its name, as the chip's manual writes it.
    pub name: Text,
    /// Its highest bit, from 0.
    pub high: u8,
    /// Its lowest bit, from 0; `high` for a field of one bit.
    pub low: u8,
    /// What it says.
    pub description: Text,
    /// The names of its values, from 0 on; may be fewer than it has values.
    pub values: Vec<Text>,
}

impl ChipMap {
    /// The register that starts at `address`.
    pub fn register(&self, address: u16) -> Option<&ChipRegister> {
        self.registers.iter().find(|register| register.address == address)
    }

    /// The register named `name`.
    pub fn named(&self, name: &str) -> Option<&ChipRegister> {
        self.registers.iter().find(|register| register.name == name)
    }

    /// The registers of `group`, by rising address.
    pub fn registers_of(&self, group: &RegisterGroup) -> impl Iterator<Item = &ChipRegister> {
        self.registers.iter().filter(|register| group.holds(register))
    }

    /// The registers no group holds, by rising address: a list shows them after the groups.
    pub fn ungrouped(&self) -> impl Iterator<Item = &ChipRegister> {
        self.registers.iter().filter(|register| !self.groups.iter().any(|group| group.holds(register)))
    }

    /// The bytes that name `register` on the bus.
    pub fn pointer(&self, register: &ChipRegister) -> Vec<u8> {
        let [high, low] = register.address.to_be_bytes();
        match self.register_address {
            AddressWidth::One => Vec::from([low]),
            AddressWidth::Two => Vec::from([high, low]),
        }
    }

    /// How many addresses `register` takes.
    pub const fn addresses_of(&self, register: &ChipRegister) -> u16 {
        match self.step {
            AddressStep::Byte => register.width.bits() / 8,
            AddressStep::Register => 1,
        }
    }
}

impl AddressWidth {
    /// The highest address it names.
    pub const fn highest(self) -> u16 {
        match self {
            Self::One => 0xff,
            Self::Two => u16::MAX,
        }
    }
}

impl ChipCheck {
    /// Whether `answer` is the one of the chip.
    pub fn is_met(&self, answer: &[u8]) -> bool {
        answer.len() == self.expect.len() && self.expect.iter().zip(answer).all(|(expected, byte)| byte & expected.mask == expected.value)
    }
}

impl RegisterGroup {
    /// Whether `register` is one of the group.
    pub fn holds(&self, register: &ChipRegister) -> bool {
        self.stretches.iter().any(|(first, last)| (*first..=*last).contains(&register.address))
    }
}

impl RegisterWidth {
    /// The width of `bytes` bytes; `None` for none or for more than four.
    pub const fn of(bytes: usize) -> Option<Self> {
        match bytes {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            3 => Some(Self::Three),
            4 => Some(Self::Four),
            _ => None,
        }
    }

    /// How many bytes it is.
    pub const fn bytes(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
            Self::Four => 4,
        }
    }

    /// How many bits it is.
    pub const fn bits(self) -> u16 {
        match self {
            Self::One => 8,
            Self::Two => 16,
            Self::Three => 24,
            Self::Four => 32,
        }
    }

    /// The largest value it holds.
    pub const fn highest(self) -> u32 {
        match self {
            Self::One => 0xff,
            Self::Two => 0xffff,
            Self::Three => 0xff_ffff,
            Self::Four => u32::MAX,
        }
    }
}

impl ChipRegister {
    /// The value the bytes `data` hold, as they came over the bus; `None` when they are more or fewer than the
    /// register is wide.
    pub fn from_bus(&self, data: &[u8]) -> Option<u32> {
        if data.len() != self.width.bytes() {
            return None;
        }
        let join = |value: u32, byte: &u8| (value << 8) | u32::from(*byte);
        Some(match self.order {
            ByteOrder::HighFirst => data.iter().fold(0, join),
            ByteOrder::LowFirst => data.iter().rev().fold(0, join),
        })
    }

    /// The bytes that write `raw`, in bus order; the bits a narrower register does not have are cut.
    pub fn to_bus(&self, raw: u32) -> Vec<u8> {
        let bytes = raw.to_le_bytes();
        let low_first = bytes.into_iter().take(self.width.bytes());
        match self.order {
            ByteOrder::LowFirst => low_first.collect(),
            ByteOrder::HighFirst => low_first.rev().collect(),
        }
    }

    /// The bits that mean something, each a 1. The others are reserved: a host writes them as 0.
    pub fn known_bits(&self) -> u32 {
        match &self.value {
            ChipValue::Bits(fields) => fields.iter().fold(0, |known, field| known | field.mask()),
            ChipValue::Number(_) => self.width.highest(),
        }
    }

    /// Its fields; none for a number.
    pub fn fields(&self) -> &[ChipField] {
        match &self.value {
            ChipValue::Bits(fields) => fields,
            ChipValue::Number(_) => &[],
        }
    }

    /// `raw` as a number before its scale: in two's complement of its own width when `signed`.
    pub fn number(&self, raw: u32, signed: bool) -> i64 {
        let value = i64::from(raw & self.width.highest());
        let sign = i64::from(self.width.highest() / 2) + 1;
        if signed && value >= sign { value - 2 * sign } else { value }
    }
}

impl ChipScale {
    /// `number` scaled, in units of its last decimal; a half is rounded away from 0.
    pub fn scaled(&self, number: i64) -> i64 {
        let product = i128::from(number) * i128::from(self.times);
        // a divisor of 0 is refused by `check_limits`
        let divide = i128::from(self.divide.max(1));
        let half = if product < 0 { -divide / 2 } else { divide / 2 };
        let scaled = (product + half) / divide + i128::from(self.plus);
        i64::try_from(scaled).unwrap_or(if scaled < 0 { i64::MIN } else { i64::MAX })
    }
}

impl ChipField {
    /// The bits of the register it covers, each a 1.
    pub fn mask(&self) -> u32 {
        crate::map::bits_between(self.high, self.low)
    }

    /// Its value in the register's value `raw`.
    pub fn of(&self, raw: u32) -> u32 {
        (raw & self.mask()).checked_shr(u32::from(self.low)).unwrap_or(0)
    }

    /// Whether it is one bit.
    pub const fn is_one_bit(&self) -> bool {
        self.high == self.low
    }
}

impl From<&'static map::RegisterMap> for ChipMap {
    /// The map with all it says; its commands stay with the static map, whose decoder alone reads them.
    fn from(map: &'static map::RegisterMap) -> Self {
        Self {
            id: map.id.into(),
            chip: map.chip.into(),
            description: map.description.into(),
            address: Some(map.address),
            register_address: AddressWidth::One,
            step: AddressStep::Byte,
            check: map.check.map(|check| ChipCheck {
                ask: check.ask.to_vec(),
                from: check.from.to_vec(),
                expect: check.expect.iter().map(|&value| ExpectedByte { mask: 0xff, value }).collect(),
            }),
            registers: map.registers.iter().map(ChipRegister::from).collect(),
            groups: map.groups.iter().map(RegisterGroup::from).collect(),
        }
    }
}

impl From<&'static map::Group> for RegisterGroup {
    fn from(group: &'static map::Group) -> Self {
        let wide = |&(first, last): &(u8, u8)| (u16::from(first), u16::from(last));
        Self {
            name: group.name.into(),
            stretches: group.stretches.iter().map(wide).collect(),
        }
    }
}

impl From<&'static map::Register> for ChipRegister {
    fn from(register: &'static map::Register) -> Self {
        Self {
            name: register.name.into(),
            address: register.address.into(),
            width: match register.width {
                Width::Byte => RegisterWidth::One,
                Width::Word => RegisterWidth::Two,
            },
            order: ByteOrder::LowFirst,
            access: register.access,
            description: register.description.into(),
            value: match &register.value {
                map::Value::Number(scale) => ChipValue::Number(scale.into()),
                map::Value::Bits(fields) => ChipValue::Bits(fields.iter().map(ChipField::from).collect()),
            },
        }
    }
}

impl From<&'static map::Scale> for ChipScale {
    fn from(scale: &'static map::Scale) -> Self {
        Self {
            signed: scale.signed,
            times: scale.times,
            divide: 1,
            plus: scale.plus,
            decimals: scale.decimals,
            unit: scale.unit.into(),
        }
    }
}

impl From<&'static map::Field> for ChipField {
    fn from(field: &'static map::Field) -> Self {
        Self {
            name: field.name.into(),
            high: field.high,
            low: field.low,
            description: field.description.into(),
            values: field.values.iter().map(|&name| name.into()).collect(),
        }
    }
}

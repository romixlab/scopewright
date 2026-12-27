//! What a project keeps of an I2C bus: the file `files/i2c/<role>/<bus>.toml` (I2C-4).
//!
//! It holds how the bus is set up, its chips with their names and maps, the saved transactions and the registers that
//! were read on a timer. It never holds that the bus is on, that a timer runs, or a signal level: opening a project
//! sends nothing, and another board may be plugged in by then.
//!
//! ```toml
//! format = "scopewright-i2c-bus"
//! version = 1
//! speed_hz = 400000
//! pullups = true
//!
//! [[chip]]
//! address = "0x40"
//! name = "main supply"
//! map = "ina226"
//! register_bytes = 2
//!
//! [[transaction]]
//! name = "WHO_AM_I"
//! addr = "0x68"
//! write = "75"
//! read = 1
//!
//! [[timer]]
//! address = "0x40"
//! register = "Bus Voltage"
//! every_ms = 100
//! ```

use crate::address::ChipAddress;
use crate::control::{SPEED_MAX, SPEED_MIN, STRETCH_MAX};
use crate::names::Bus;
use crate::saved::{Saved, SavedError};
use crate::text::{TextError, parse_address};
use core::fmt;
use serde::{Deserialize, Serialize};
use sw_library_api::{I2C_TRANSACTIONS_MAX, I2cTransactionOwned, ID_MAX, NAME_MAX};
use sw_regmap::RegisterWidth;
use sw_regmap::addresses::{ADDRESS_MAX, ADDRESS_MIN};
use ww_si::{Bytes, Hz, Millis};

/// Most bytes of a bus's file.
pub const FILE_MAX: Bytes<u64> = Bytes::new(256 * 1024);
/// Most chips of one bus: as many as it has 7-bit addresses.
pub const CHIPS_MAX: usize = 128;
/// Most saved transactions of one bus.
pub const TRANSACTIONS_MAX: usize = I2C_TRANSACTIONS_MAX;
/// Most registers read on a timer on one bus.
pub const TIMERS_MAX: usize = 32;
/// Shortest time between two reads of a register.
pub const EVERY_MIN: Millis<u32> = Millis::new(10);
/// Longest time between two reads of a register.
pub const EVERY_MAX: Millis<u32> = Millis::new(3_600_000);
/// The time between two reads unless another one was chosen.
pub const EVERY_PRESET: Millis<u32> = Millis::new(100);

/// What the file names its format.
const FORMAT: &str = "scopewright-i2c-bus";
/// The version of the format written.
const FORMAT_VERSION: u32 = 1;

/// What a project keeps of a bus; empty for a bus without a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BusFile {
    /// The clock it is turned on with; `None` for the preset.
    pub speed: Option<Hz<u32>>,
    /// How long a chip may hold the clock low; `None` for the device's own time.
    pub stretch_timeout: Option<Millis<u32>>,
    /// Whether the device's own pull-ups are wanted; off, the board has them.
    pub pullups: bool,
    /// The chips a person named, gave a map or added, by rising address.
    pub chips: Vec<BusChip>,
    /// The saved transactions, in the order a person arranged them.
    pub transactions: Vec<I2cTransactionOwned>,
    /// The registers that were read on a timer.
    pub timers: Vec<RegisterTimer>,
}

/// A chip of a bus as a person keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusChip {
    /// Its address, of 7 bits or of 10.
    pub address: ChipAddress,
    /// What a person called it; may be empty.
    pub name: String,
    /// The id of its register map; `None` for a chip without one.
    pub map: Option<String>,
    /// How many bytes one of its registers holds, for a chip without a map.
    pub width: RegisterWidth,
}

/// A register that was read on a timer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterTimer {
    /// The 7-bit address of its chip, which has a map; [ADDRESS_MIN] to [ADDRESS_MAX].
    pub address: u8,
    /// Its name in that map.
    pub register: String,
    /// The time between two reads.
    pub every: Millis<u32>,
}

/// Why a text is no bus's file.
#[derive(Debug)]
pub enum FileError {
    /// It is no TOML of this form; the cause names the line.
    Toml(toml::de::Error),
    /// It could not be written as TOML.
    Write(toml::ser::Error),
    /// It is another format, or a version this app does not read.
    Format(String, u32),
    /// It is longer than [FILE_MAX].
    TooLong,
    /// The transaction at this place, from 1, is none.
    Transaction(usize, SavedError),
    /// An address is none.
    Address(TextError),
    /// Something in it is outside its limit.
    Limit(Limit),
}

/// What of a bus's file can be outside its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// The clock: [SPEED_MIN] to [SPEED_MAX].
    Speed,
    /// The stretch timeout: 1 ms to [STRETCH_MAX].
    Stretch,
    /// The addresses of the chips: once each.
    ChipTwice,
    /// The address of a timer: [ADDRESS_MIN] to [ADDRESS_MAX].
    TimerAddress,
    /// The width of a register: 1 to 4 bytes.
    Width,
    /// A name, an id or the name of a register: too long, or empty where one is needed.
    Name,
    /// The time between two reads: [EVERY_MIN] to [EVERY_MAX].
    Every,
    /// More chips, transactions or timers than a bus has.
    Count,
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Speed => write!(f, "the speed is {} to {} Hz", SPEED_MIN.get(), SPEED_MAX.get()),
            Self::Stretch => write!(f, "the stretch timeout is 1 to {} ms", STRETCH_MAX.get()),
            Self::ChipTwice => f.write_str("no two chips have the same address"),
            Self::TimerAddress => write!(f, "a timer reads a chip at 0x{ADDRESS_MIN:02X} to 0x{ADDRESS_MAX:02X}"),
            Self::Width => f.write_str("a register is 1 to 4 bytes wide"),
            Self::Name => write!(f, "a name is at most {NAME_MAX} bytes, and a register's is not empty"),
            Self::Every => write!(f, "a register is read every {} to {} ms", EVERY_MIN.get(), EVERY_MAX.get()),
            Self::Count => {
                write!(f, "a bus has at most {CHIPS_MAX} chips, {TRANSACTIONS_MAX} transactions and {TIMERS_MAX} timers")
            }
        }
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(why) => write!(f, "the file is not of the form of a bus's file: {why}"),
            Self::Write(why) => write!(f, "the bus's file could not be written: {why}"),
            Self::Format(format, version) => write!(f, "the file is {format} version {version}, which this app does not read"),
            Self::TooLong => write!(f, "a bus's file is at most {} bytes", FILE_MAX.get()),
            Self::Transaction(at, why) => write!(f, "transaction {at}: {why}"),
            Self::Address(why) => write!(f, "an address in the file: {why}"),
            Self::Limit(why) => why.fmt(f),
        }
    }
}

impl core::error::Error for FileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Toml(why) => Some(why),
            Self::Write(why) => Some(why),
            Self::Transaction(_, why) => Some(why),
            Self::Address(why) => Some(why),
            Self::Format(..) | Self::TooLong | Self::Limit(_) => None,
        }
    }
}

/// The file as TOML.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    #[serde(rename = "speed_hz", default, skip_serializing_if = "Option::is_none")]
    speed: Option<u32>,
    #[serde(rename = "stretch_timeout_ms", default, skip_serializing_if = "Option::is_none")]
    // spirit-level: allow(exact-units-quantity) the bare number of the file, typed as soon as it is read
    stretch_timeout: Option<u32>,
    #[serde(default)]
    pullups: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chip: Vec<FileChip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    transaction: Vec<Saved>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    timer: Vec<FileTimer>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileChip {
    address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    map: Option<String>,
    #[serde(rename = "register_bytes", default = "one")]
    width: usize,
}

/// The width of a register the file does not tell.
const fn one() -> usize {
    1
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileTimer {
    address: String,
    register: String,
    #[serde(rename = "every_ms")]
    every: u32,
}

/// The address that `text` names.
fn chip_address(text: &str) -> Result<ChipAddress, FileError> {
    parse_address(text).map(ChipAddress::from).map_err(FileError::Address)
}

/// `Err` with `limit` unless `holds`.
fn hold(holds: bool, limit: Limit) -> Result<(), FileError> {
    if holds { Ok(()) } else { Err(FileError::Limit(limit)) }
}

impl BusFile {
    /// Where the project keeps the file of `bus`.
    pub fn path(bus: &Bus) -> String {
        format!("files/i2c/{}/{}.toml", bus.role(), bus.path())
    }

    /// The chip at `address`.
    pub fn chip(&self, address: ChipAddress) -> Option<&BusChip> {
        self.chips.iter().find(|chip| chip.address == address)
    }

    /// The chip at `address` to change, made without a name and a map when there is none.
    pub fn chip_mut(&mut self, address: ChipAddress) -> &mut BusChip {
        let at = self.chips.partition_point(|chip| chip.address < address);
        if self.chips.get(at).is_none_or(|chip| chip.address != address) {
            let chip = BusChip {
                address,
                name: String::new(),
                map: None,
                width: RegisterWidth::One,
            };
            self.chips.insert(at, chip);
        }
        &mut self.chips[at]
    }

    /// What the file `text` holds.
    ///
    /// # Errors
    ///
    /// [FileError] for a text that is no bus's file, or one with something outside its limit.
    pub fn parse(text: &str) -> Result<Self, FileError> {
        if text.len() as u64 > FILE_MAX.get() {
            return Err(FileError::TooLong);
        }
        let file: File = toml::from_str(text).map_err(FileError::Toml)?;
        if file.format != FORMAT || file.version != FORMAT_VERSION {
            return Err(FileError::Format(file.format, file.version));
        }
        let mut chips = file.chip.into_iter().map(BusChip::try_from).collect::<Result<Vec<_>, _>>()?;
        chips.sort_by_key(|chip| chip.address);
        let transaction = |(at, saved): (usize, &Saved)| saved.transaction().map_err(|why| FileError::Transaction(at + 1, why));
        let read = Self {
            speed: file.speed.map(Hz::new),
            stretch_timeout: file.stretch_timeout.map(Millis::new),
            pullups: file.pullups,
            chips,
            transactions: file.transaction.iter().enumerate().map(transaction).collect::<Result<_, _>>()?,
            timers: file.timer.into_iter().map(RegisterTimer::try_from).collect::<Result<_, _>>()?,
        };
        read.check_limits()?;
        Ok(read)
    }

    /// The file's text.
    ///
    /// # Errors
    ///
    /// [FileError::Limit] when something is outside its limit, so nothing is kept that could not be read again.
    pub fn text(&self) -> Result<String, FileError> {
        self.check_limits()?;
        let file = File {
            format: FORMAT.to_owned(),
            version: FORMAT_VERSION,
            speed: self.speed.map(Hz::get),
            stretch_timeout: self.stretch_timeout.map(Millis::get),
            pullups: self.pullups,
            chip: self.chips.iter().map(FileChip::from).collect(),
            transaction: self.transactions.iter().map(Saved::of).collect(),
            timer: self.timers.iter().map(FileTimer::from).collect(),
        };
        let text = toml::to_string(&file).map_err(FileError::Write)?;
        if text.len() as u64 > FILE_MAX.get() {
            return Err(FileError::TooLong);
        }
        Ok(text)
    }

    /// Holds it to the limits of a bus.
    ///
    /// # Errors
    ///
    /// [FileError::Limit] with the first thing outside its limit.
    pub fn check_limits(&self) -> Result<(), FileError> {
        hold(self.speed.is_none_or(|speed| (SPEED_MIN..=SPEED_MAX).contains(&speed)), Limit::Speed)?;
        let stretch = Millis::new(1)..=STRETCH_MAX;
        hold(self.stretch_timeout.is_none_or(|time| stretch.contains(&time)), Limit::Stretch)?;
        hold(
            self.chips.len() <= CHIPS_MAX && self.transactions.len() <= TRANSACTIONS_MAX && self.timers.len() <= TIMERS_MAX,
            Limit::Count,
        )?;
        self.check_chips()?;
        self.timers.iter().try_for_each(RegisterTimer::check_limits)
    }

    fn check_chips(&self) -> Result<(), FileError> {
        hold(self.chips.is_sorted_by(|a, b| a.address < b.address), Limit::ChipTwice)?;
        hold(self.chips.iter().all(|chip| chip.name.len() <= NAME_MAX), Limit::Name)?;
        let mut maps = self.chips.iter().filter_map(|chip| chip.map.as_ref());
        hold(maps.all(|map| (1..=ID_MAX).contains(&map.len())), Limit::Name)
    }
}

impl RegisterTimer {
    fn check_limits(&self) -> Result<(), FileError> {
        hold((ADDRESS_MIN..=ADDRESS_MAX).contains(&self.address), Limit::TimerAddress)?;
        hold((1..=NAME_MAX).contains(&self.register.len()), Limit::Name)?;
        hold((EVERY_MIN..=EVERY_MAX).contains(&self.every), Limit::Every)
    }
}

impl TryFrom<FileChip> for BusChip {
    type Error = FileError;

    fn try_from(chip: FileChip) -> Result<Self, FileError> {
        Ok(Self {
            address: chip_address(&chip.address)?,
            name: chip.name,
            map: chip.map,
            width: RegisterWidth::of(chip.width).ok_or(FileError::Limit(Limit::Width))?,
        })
    }
}

impl From<&BusChip> for FileChip {
    fn from(chip: &BusChip) -> Self {
        Self {
            address: chip.address.text(),
            name: chip.name.clone(),
            map: chip.map.clone(),
            width: chip.width.bytes(),
        }
    }
}

impl TryFrom<FileTimer> for RegisterTimer {
    type Error = FileError;

    fn try_from(timer: FileTimer) -> Result<Self, FileError> {
        Ok(Self {
            address: chip_address(&timer.address)?.usual().ok_or(FileError::Limit(Limit::TimerAddress))?,
            register: timer.register,
            every: Millis::new(timer.every),
        })
    }
}

impl From<&RegisterTimer> for FileTimer {
    fn from(timer: &RegisterTimer) -> Self {
        Self {
            address: format!("0x{:02X}", timer.address),
            register: timer.register.clone(),
            every: timer.every.get(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_library_api::I2cTransactionKindOwned;
    use ww_api::prelude::MaxLen;
    use ww_i2c::I2cAddress;

    /// The 7-bit address `number`.
    fn at(number: u8) -> ChipAddress {
        ChipAddress::seven(number).expect("7-bit")
    }

    fn file() -> BusFile {
        let kind = I2cTransactionKindOwned::WriteRead {
            write: MaxLen::new(vec![0x75]).expect("short"),
            len: Bytes::new(1),
        };
        let transaction = I2cTransactionOwned {
            name: MaxLen::new("WHO_AM_I".to_owned()).expect("short"),
            addr: I2cAddress::seven(0x68).expect("7-bit"),
            kind,
        };
        let mut file = BusFile {
            speed: Some(SPEED_MAX),
            pullups: true,
            transactions: vec![transaction],
            timers: vec![RegisterTimer {
                address: 0x40,
                register: "Bus Voltage".to_owned(),
                every: EVERY_PRESET,
            }],
            ..BusFile::default()
        };
        file.chip_mut(at(0x68)).name = "gyro".to_owned();
        let supply = file.chip_mut(at(0x40));
        (supply.map, supply.width) = (Some("ina226".to_owned()), RegisterWidth::Two);
        file
    }

    #[test]
    fn a_file_reads_back_as_written() {
        let text = file().text().expect("within the limits");
        assert!(text.contains("speed_hz = 400000") && text.contains(r#"address = "0x40""#), "{text}");
        assert_eq!(BusFile::parse(&text).expect("its own text"), file());
        let empty = BusFile::default();
        assert_eq!(BusFile::parse(&empty.text().expect("no limit")).expect("its own text"), empty);
    }

    #[test]
    fn a_chip_is_kept_once_and_in_order() {
        let mut file = file();
        file.chip_mut(at(0x40)).name = "main supply".to_owned();
        assert_eq!(file.chips.iter().map(|chip| chip.address).collect::<Vec<_>>(), [at(0x40), at(0x68)]);
        assert_eq!(file.chip(at(0x40)).map(|chip| chip.name.as_str()), Some("main supply"));
        assert_eq!(file.chip(at(0x41)), None);
    }

    #[test]
    fn a_chip_with_an_address_few_have_reads_back() {
        let mut file = file();
        let ten = ChipAddress::ten(0x068).expect("10-bit");
        for address in [at(0x78), ten] {
            file.chip_mut(address).map = Some("ina226".to_owned());
        }
        let text = file.text().expect("within the limits");
        assert!(text.contains(r#"address = "0x78""#) && text.contains(r#"address = "0x068""#), "{text}");
        let read = BusFile::parse(&text).expect("its own text");
        assert_eq!(read, file);
        assert_eq!(read.chip(at(0x68)).map(|chip| chip.name.as_str()), Some("gyro"), "10 bits are another chip");
        assert_eq!(read.chip(ten).and_then(|chip| chip.map.as_deref()), Some("ina226"));
    }

    #[test]
    fn a_file_has_its_place_in_the_project() {
        let bus = Bus::new("pw0", "i2c[0]").expect("a bus");
        assert_eq!(BusFile::path(&bus), "files/i2c/pw0/i2c[0].toml");
    }

    #[test]
    fn what_is_outside_a_limit_is_neither_written_nor_read() {
        let limit = |change: fn(&mut BusFile)| {
            let mut file = file();
            change(&mut file);
            match file.text() {
                Err(FileError::Limit(limit)) => limit,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(limit(|file| file.speed = Some(Hz::new(1_000_000))), Limit::Speed);
        assert_eq!(limit(|file| file.stretch_timeout = Some(Millis::new(0))), Limit::Stretch);
        assert_eq!(limit(|file| file.chips.reverse()), Limit::ChipTwice);
        assert_eq!(limit(|file| file.timers[0].address = 0x78), Limit::TimerAddress);
        assert_eq!(limit(|file| file.chip_mut(at(0x40)).name = "x".repeat(NAME_MAX + 1)), Limit::Name);
        assert_eq!(limit(|file| file.timers[0].every = Millis::new(9)), Limit::Every);
        assert_eq!(limit(|file| file.timers = vec![file.timers[0].clone(); TIMERS_MAX + 1]), Limit::Count);
    }

    #[test]
    fn a_text_that_is_no_file_says_why() {
        let parse = |body: &str| {
            let text = format!("format = \"scopewright-i2c-bus\"\nversion = 1\n{body}");
            BusFile::parse(&text).expect_err("it is wrong").to_string()
        };
        assert!(parse("is_on = true").contains("is_on"), "that a bus is on is never kept");
        assert!(parse("[[chip]]\naddress = \"0x40\"\nregister_bytes = 5").contains("1 to 4 bytes"));
        assert!(parse("[[chip]]\naddress = \"0x40\"\n[[chip]]\naddress = \"0x40\"").contains("no two"));
        assert!(parse("[[transaction]]\naddr = \"0x40\"").contains("transaction 1: a transaction writes or reads"));
        assert!(BusFile::parse("format = \"scopewright-i2c-bus\"\nversion = 2").is_err());
    }
}

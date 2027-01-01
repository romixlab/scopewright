//! The text `metadata` of a session file: its rate and its channels, as sigrok's page of the format describes them.

use crate::lane::{CHANNELS_MAX, Line};
use core::fmt;
use std::collections::BTreeMap;
use ww_si::exact_units::Ratio64;
use ww_si::units::Channel;
use ww_si::{Bytes, Count, Index};

/// Longest text that is read.
pub const METADATA_MAX: Bytes<u64> = Bytes::new(1 << 20);
/// Most analog channels.
pub const ANALOGS_MAX: Count<Channel, u32> = Count::new(256);
/// Most bytes of a sample of all digital channels: a bit for each.
const UNIT_MAX: Bytes<u32> = Bytes::new(CHANNELS_MAX.get() / 8);
/// The files of analog samples of the first device begin with this.
const ANALOG_FILE: &str = "analog-1-";
/// Most digits of a rate, and most of them behind the point.
const RATE_DIGITS_MAX: (usize, usize) = (18, 9);

/// Why the text describes no capture that can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetadataError {
    /// It has no section of a device.
    NoDevice,
    /// Its device has no channel that is switched on.
    NoChannels,
    /// It has digital channels, and these are the bytes it says a sample of them has.
    Unit(String),
    /// A digital channel has a number that no sample has a bit for.
    Beyond {
        /// The number of the channel, from 1.
        channel: u32,
        /// The bits of a sample.
        bits: u32,
    },
    /// It has too many analog channels.
    TooMany,
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => f.write_str("the description of the capture names no device"),
            Self::NoChannels => f.write_str("the capture has no channel"),
            Self::Unit(text) => write!(f, "a digital sample is said to have {text:?} bytes, and 1 to {} are read", UNIT_MAX.get()),
            Self::Beyond { channel, bits } => write!(f, "digital channel {channel} has no bit in a sample of {bits} bits"),
            Self::TooMany => write!(f, "the capture has more than {} analog channels", ANALOGS_MAX.get()),
        }
    }
}

impl core::error::Error for MetadataError {}

/// The digital channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logic {
    /// What the files of their samples are called.
    pub file: String,
    /// The bytes of a sample of all of them.
    pub unit: Bytes<u32>,
    /// Those that are switched on. Channel 0 has the lowest bit of the first byte.
    pub lines: Vec<Line>,
}

/// An analog channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analog {
    /// What the files of its samples are called.
    pub file: String,
    /// Its name.
    pub name: String,
}

/// What the text says of the first device.
#[derive(Debug, Clone, PartialEq)]
pub struct Metadata {
    /// The samples a second; `None` where it does not say them.
    pub rate: Option<Ratio64>,
    /// The digital channels.
    pub logic: Option<Logic>,
    /// The analog channels.
    pub analogs: Vec<Analog>,
    /// The devices beside the first, which are not read.
    pub others: u32,
}

impl Metadata {
    /// Reads the text.
    ///
    /// # Errors
    ///
    /// [MetadataError] when it describes no capture that can be read.
    pub fn read(text: &[u8]) -> Result<Self, MetadataError> {
        let text = String::from_utf8_lossy(text);
        let (values, devices) = first_device(&text);
        if devices == 0 {
            return Err(MetadataError::NoDevice);
        }
        let metadata = Self {
            rate: values.get("samplerate").and_then(|text| rate(text)),
            logic: logic(&values)?,
            analogs: analogs(&values)?,
            others: devices - 1,
        };
        if metadata.logic.is_none() && metadata.analogs.is_empty() {
            return Err(MetadataError::NoChannels);
        }
        Ok(metadata)
    }
}

/// The values of the first section of a device, and how many such sections there are.
fn first_device(text: &str) -> (BTreeMap<&str, &str>, u32) {
    let mut values = BTreeMap::new();
    let mut devices = 0;
    let mut is_device = false;
    let lines = text.split(['\n', '\r']).map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    for line in lines {
        if let Some(section) = line.strip_prefix('[') {
            is_device = section.starts_with("device");
            devices += u32::from(is_device);
        } else if let Some((key, value)) = line.split_once('=').filter(|_| is_device && devices == 1) {
            values.insert(key.trim(), value.trim());
        }
    }
    (values, devices)
}

/// The keys of `values` that are `word` and a number from 1, with that number, in its order.
fn numbered<'t>(values: &BTreeMap<&'t str, &'t str>, word: &str) -> BTreeMap<u32, &'t str> {
    let number = |key: &str| key.strip_prefix(word)?.parse::<u32>().ok().filter(|number| *number > 0);
    values.iter().filter_map(|(key, value)| Some((number(key)?, *value))).collect()
}

fn logic(values: &BTreeMap<&str, &str>) -> Result<Option<Logic>, MetadataError> {
    let probes = numbered(values, "probe");
    let Some(file) = values.get("capturefile").filter(|_| !probes.is_empty()) else {
        return Ok(None);
    };
    let unit = values.get("unitsize").copied().unwrap_or("1");
    let bytes = unit.parse::<u32>().ok().filter(|bytes| (1..=UNIT_MAX.get()).contains(bytes));
    let bytes = bytes.ok_or_else(|| MetadataError::Unit(unit.chars().take(16).collect()))?;
    let bits = bytes * 8;
    let lines = probes.into_iter().map(|(channel, name)| {
        let number = u8::try_from(channel - 1).ok().filter(|_| channel <= bits);
        let number = number.ok_or(MetadataError::Beyond { channel, bits })?;
        Ok(Line { number: Index::new(number), name: name.to_owned() })
    });
    Ok(Some(Logic {
        file: (*file).to_owned(),
        unit: Bytes::new(bytes),
        lines: lines.collect::<Result<_, _>>()?,
    }))
}

fn analogs(values: &BTreeMap<&str, &str>) -> Result<Vec<Analog>, MetadataError> {
    let analogs = numbered(values, "analog");
    if analogs.len() > ANALOGS_MAX.get() as usize {
        return Err(MetadataError::TooMany);
    }
    let analog = |(number, name): (u32, &str)| Analog { file: format!("{ANALOG_FILE}{number}"), name: name.to_owned() };
    Ok(analogs.into_iter().map(analog).collect())
}

/// The rate that `text` says, such as `200 kHz` or `1.5 MHz`; `None` for none or zero.
fn rate(text: &str) -> Option<Ratio64> {
    let end = text.find(|letter: char| !letter.is_ascii_digit() && letter != '.').unwrap_or(text.len());
    let (number, unit) = text.split_at_checked(end)?;
    decimal(number)?.checked_mul(Ratio64::int(hertz_in(unit.trim())?)?)
}

/// The hertz in a `unit` of a rate; `None` for another unit.
fn hertz_in(unit: &str) -> Option<u64> {
    match unit.to_ascii_lowercase().as_str() {
        "" | "hz" => Some(1),
        "khz" => Some(1_000),
        "mhz" => Some(1_000_000),
        "ghz" => Some(1_000_000_000),
        _ => None,
    }
}

/// The `number` of digits with at most one point, exactly; `None` for zero, or more digits than are read.
fn decimal(number: &str) -> Option<Ratio64> {
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    if whole.len() + part.len() > RATE_DIGITS_MAX.0 || part.len() > RATE_DIGITS_MAX.1 {
        return None;
    }
    let digits: u64 = format!("{whole}{part}").parse().ok().filter(|digits| *digits > 0)?;
    let parts = 10_u64.checked_pow(u32::try_from(part.len()).ok()?)?;
    Ratio64::new(digits, parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_exact_in_every_unit() {
        let parts = |text| rate(text).map(Ratio64::parts);
        assert_eq!(parts("200 kHz"), Some((200_000, 1)));
        assert_eq!(parts("1.5 MHz"), Some((1_500_000, 1)));
        assert_eq!(parts("12.345 kHz"), Some((12_345, 1)));
        assert_eq!(parts("1 GHz"), Some((1_000_000_000, 1)));
        assert_eq!(parts("12 Hz"), Some((12, 1)));
        assert_eq!(parts("2.5"), Some((5, 2)));
        for text in ["", "0 Hz", "fast", "1 day", "1.2.3 Hz", "-5 Hz", "99999999999999999999 GHz"] {
            assert_eq!(parts(text), None, "{text:?}");
        }
    }

    #[test]
    fn channels_that_are_switched_off_are_left_out() {
        let text = b"# by hand\r\n[global]\r\nsigrok version=0.5.2\r\n\r\n[device 1]\r\ncapturefile = logic-1\r\ntotal probes=4\r\n\
samplerate=1 MHz\r\ntotal analog=1\r\nprobe2=SDA\r\nprobe4=SCL\r\nanalog5=VCC\r\nunitsize=1\r\n[device 2]\r\nprobe1=no\r\n";
        let metadata = Metadata::read(text).expect("it reads");
        let logic = metadata.logic.expect("digital channels");
        let lines: Vec<_> = logic.lines.iter().map(|line| (line.number.get(), line.name.as_str())).collect();
        assert_eq!(lines, [(1, "SDA"), (3, "SCL")]);
        assert_eq!((logic.file.as_str(), logic.unit.get(), metadata.others), ("logic-1", 1, 1));
        let analog = Analog { file: "analog-1-5".to_owned(), name: "VCC".to_owned() };
        assert_eq!(metadata.analogs, [analog]);
    }

    #[test]
    fn a_text_that_describes_no_capture_is_refused() {
        let read = |text: &str| Metadata::read(text.as_bytes()).expect_err("no capture");
        assert_eq!(read("[global]\nprobe1=a\n"), MetadataError::NoDevice);
        assert_eq!(read("[device 1]\ncapturefile=logic-1\n"), MetadataError::NoChannels);
        let logic = |rest: &str| read(&format!("[device 1]\ncapturefile=logic-1\n{rest}"));
        assert_eq!(logic("probe1=a\nunitsize=0"), MetadataError::Unit("0".to_owned()));
        assert_eq!(logic("probe9=a\nunitsize=1"), MetadataError::Beyond { channel: 9, bits: 8 });
    }
}

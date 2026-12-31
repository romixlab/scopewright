//! What a project keeps of a CAN bus: the file `files/can/<role>/<bus>.toml`.
//!
//! It holds the DBC file that names the bus's signals, the signals shown on lanes and the saved frames. It never holds that
//! a frame is sent on a timer: opening a project sends nothing.
//!
//! ```toml
//! format = "scopewright-can-bus"
//! version = 1
//! dbc = "files/can/engine.dbc"
//! lanes = ["Engine.Speed"]
//!
//! [[frame]]
//! name = "wake up"
//! id = "0x123"
//! data = "01 A0"
//! every = "100 ms"
//! ```

use core::fmt;
use serde::{Deserialize, Serialize};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};

/// Most bytes of a bus's file.
pub const FILE_MAX: Bytes<u64> = Bytes::new(256 * 1024);
/// Most saved frames of one bus.
pub const FRAMES_MAX: Count<Item, u32> = Count::new(256);
/// Most lanes of one bus: as many as `session.can.attach_dbc` takes.
pub const LANES_MAX: Count<Item, u32> = Count::new(64);

/// What the file names its format.
const FORMAT: &str = "scopewright-can-bus";
/// The version of the format written.
const FORMAT_VERSION: u32 = 1;

/// What a project keeps of a bus; empty for a bus without a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BusFile {
    /// The path of the DBC file in the project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dbc: Option<String>,
    /// The signals shown on lanes of their own: `Engine.Speed`.
    pub lanes: Vec<String>,
    /// The saved frames, in the order a person arranged them.
    #[serde(rename = "frame")]
    pub frames: Vec<SavedFrame>,
}

/// A frame saved to be sent, as the person typed it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedFrame {
    pub name: String,
    /// Its identifier in hex; one of eight digits has 29 bits.
    pub id: String,
    /// Its data in hex.
    pub data: String,
    /// The time between two sends that was chosen last: `100 ms`.
    #[serde(with = "ww_si::exact_units::serde::with_unit::option", skip_serializing_if = "Option::is_none")]
    pub every: Option<Millis<u32>>,
}

impl SavedFrame {
    /// Whether its identifier has 29 bits: it is written with eight digits.
    #[must_use]
    pub fn is_extended(&self) -> bool {
        self.digits().len() == 8
    }

    /// The digits of its identifier, without the `0x` before them.
    #[must_use]
    pub fn digits(&self) -> &str {
        let id = self.id.trim();
        id.strip_prefix("0x").or_else(|| id.strip_prefix("0X")).unwrap_or(id)
    }
}

/// The file as it is written: its format before what it holds.
#[derive(Serialize, Deserialize)]
struct Whole {
    format: String,
    version: u32,
    #[serde(flatten)]
    file: BusFile,
}

/// Why a text is no file of a bus, or a bus has no text.
#[derive(Debug)]
pub enum BusFileError {
    /// It is longer than [FILE_MAX].
    TooLong,
    /// It is no TOML, or lacks what the file has.
    Parse(toml::de::Error),
    /// It does not write as TOML.
    Write(toml::ser::Error),
    /// It names another format.
    OtherFormat(String),
    /// A newer app wrote it, in this version of the format.
    Newer(u32),
    /// It has more frames than [FRAMES_MAX] or more lanes than [LANES_MAX].
    TooMany,
}

impl fmt::Display for BusFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the file of a CAN bus has at most {}", FILE_MAX),
            Self::Parse(why) => why.fmt(f),
            Self::Write(why) => why.fmt(f),
            Self::OtherFormat(format) => write!(f, "the file says it is {format}, not {FORMAT}"),
            Self::Newer(version) => write!(f, "a newer app wrote the file, in version {version} of its format"),
            Self::TooMany => write!(f, "a bus keeps at most {} frames and {} lanes", FRAMES_MAX.get(), LANES_MAX.get()),
        }
    }
}

impl core::error::Error for BusFileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Parse(why) => Some(why),
            Self::Write(why) => Some(why),
            Self::TooLong | Self::OtherFormat(_) | Self::Newer(_) | Self::TooMany => None,
        }
    }
}

/// The names of devices of Windows, which no file has there, also with an ending.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];

/// `name` as one part of a path: what separates parts or is not seen becomes `_`.
fn segment(name: &str) -> String {
    let is_plain = |c: char| c.is_alphanumeric() || " ._-[]()+#@,=&".contains(c);
    let mut part: String = name.chars().map(|c| if is_plain(c) { c } else { '_' }).collect();
    let stem = part.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.trim_end_matches(|c: char| c.is_numeric()).to_lowercase();
    if DEVICES.contains(&stem.as_str()) {
        part.insert(0, '_');
    }
    if part.is_empty() || part.ends_with(['.', ' ']) {
        part.push('_');
    }
    part
}

impl BusFile {
    /// The path in a project of the file of the bus at `bus` (`can[0]`) of the device of `role`.
    #[must_use]
    pub fn path(role: &str, bus: &str) -> String {
        format!("files/can/{role}/{bus}.toml")
    }

    /// The path in a project of the file of a recorded bus, `source` its role and path as a decoder reads it: the one of the
    /// device's bus for a stream of its frames (`pw0`, `can[0].rx`), one of its own for a log (`drive.log`, `can0`), whose
    /// names come from outside and are mended to be parts of a path on every system.
    #[must_use]
    pub fn path_of_recorded((role, bus): (&str, &str)) -> String {
        let bus = bus.strip_suffix(".rx").filter(|bus| !bus.is_empty()).unwrap_or(bus);
        Self::path(&segment(role), &segment(bus))
    }

    /// The file `text` holds.
    ///
    /// # Errors
    ///
    /// Why it is none.
    pub fn parse(text: &str) -> Result<Self, BusFileError> {
        if text.len() as u64 > FILE_MAX.get() {
            return Err(BusFileError::TooLong);
        }
        let whole: Whole = toml::from_str(text).map_err(BusFileError::Parse)?;
        if whole.format != FORMAT {
            return Err(BusFileError::OtherFormat(whole.format));
        }
        if whole.version > FORMAT_VERSION {
            return Err(BusFileError::Newer(whole.version));
        }
        whole.file.within()
    }

    /// The text of the file.
    ///
    /// # Errors
    ///
    /// When it holds more than a file may.
    pub fn text(&self) -> Result<String, BusFileError> {
        let whole = Whole {
            format: FORMAT.to_owned(),
            version: FORMAT_VERSION,
            file: self.clone().within()?,
        };
        toml::to_string(&whole).map_err(BusFileError::Write)
    }

    fn within(self) -> Result<Self, BusFileError> {
        if self.frames.len() > FRAMES_MAX.get() as usize || self.lanes.len() > LANES_MAX.get() as usize {
            return Err(BusFileError::TooMany);
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_bus_has_the_file_of_its_device_or_one_of_its_log() {
        let of = |role, bus| BusFile::path_of_recorded((role, bus));
        assert_eq!(of("pw0", "can[0].rx"), BusFile::path("pw0", "can[0]"));
        assert_eq!(of("drive.log", "can0"), "files/can/drive.log/can0.toml");
        assert_eq!(of("..", "a/b:c\\d\n"), "files/can/.._/a_b_c_d_.toml");
        assert_eq!(of("COM1.log", ".rx"), "files/can/_COM1.log/.rx.toml");
        assert_eq!(of("", "nul"), "files/can/_/_nul.toml");
    }

    #[test]
    fn a_file_is_read_as_it_was_written() {
        let frame = SavedFrame {
            name: "wake up".to_owned(),
            id: "0x123".to_owned(),
            data: "01 A0".to_owned(),
            every: Some(Millis::new(100)),
        };
        let file = BusFile {
            dbc: Some("files/can/engine.dbc".to_owned()),
            lanes: vec!["Engine.Speed".to_owned()],
            frames: vec![frame],
        };
        let text = file.text().expect("it writes");
        assert!(text.starts_with("format = \"scopewright-can-bus\"\nversion = 1\n"), "{text}");
        assert_eq!(BusFile::parse(&text).expect("it reads"), file);
        assert_eq!(BusFile::path("nb0", "can[0]"), "files/can/nb0/can[0].toml");
    }

    #[test]
    fn an_identifier_of_eight_digits_has_29_bits() {
        let of = |id: &str| SavedFrame { id: id.to_owned(), ..SavedFrame::default() };
        for (id, digits, is_extended) in [
            ("0x123", "123", false),
            ("00000123", "00000123", true),
            (" 0x18FF0001 ", "18FF0001", true),
        ] {
            assert_eq!((of(id).digits(), of(id).is_extended()), (digits, is_extended), "{id}");
        }
    }

    #[test]
    fn a_file_of_a_newer_app_or_another_kind_is_refused() {
        let parse = |text: &str| BusFile::parse(text).expect_err("refused").to_string();
        assert!(parse("format = \"scopewright-can-bus\"\nversion = 2").contains("newer app"));
        assert!(parse("format = \"scopewright-i2c-bus\"\nversion = 1").contains("scopewright-i2c-bus"));
        let many = BusFile { lanes: vec![String::new(); 65], ..BusFile::default() };
        assert!(matches!(many.text(), Err(BusFileError::TooMany)));
    }
}

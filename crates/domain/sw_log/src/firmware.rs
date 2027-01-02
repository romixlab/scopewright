//! The file a firmware was built as: its table reads the frames of the log (LOG-1).
//!
//! The file and the frames come from outside: a frame that cannot be read is an error of that frame alone.

use crate::build_id::BuildId;
use crate::decode::{self, Frame, Unread};
use crate::lines::What;
pub use crate::table::TableError;
use crate::table::{Encoding, Table};
use crate::{rzcobs, show};
use object::Object as _;
use std::{fmt, io};
use ww_log::{DefmtEncoding, DefmtInfoOwned};
use ww_si::Bytes;

/// The largest firmware file that is opened. Its debug information is the most of it.
pub const FILE_MAX: Bytes<u64> = Bytes::new(256 << 20);

/// Why a file cannot read a device's log.
#[derive(Debug)]
pub enum FirmwareError {
    /// The file cannot be read.
    Io(io::Error),
    /// It is larger than [`FILE_MAX`].
    TooLarge,
    /// It is no firmware file, or one of a defmt this app does not know.
    Unreadable(TableError),
    /// It logs nothing with defmt.
    NoLog,
    /// It is of another build than the device runs.
    OtherBuild,
    /// Its log is encoded in another way than the device's.
    OtherEncoding,
}

impl fmt::Display for FirmwareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "The file cannot be read: {error}"),
            Self::TooLarge => write!(f, "The file is larger than {} MiB.", FILE_MAX.get() >> 20),
            Self::Unreadable(error) => write!(f, "This is not a firmware file the app can read: {error}"),
            Self::NoLog => f.write_str("This firmware has no defmt log."),
            Self::OtherBuild => f.write_str("The device runs another build than this file."),
            Self::OtherEncoding => f.write_str("The device encodes its log in another way than this file."),
        }
    }
}

impl std::error::Error for FirmwareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Unreadable(error) => Some(error),
            _ => None,
        }
    }
}

/// How sure it is that a file belongs to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Both name the same build.
    Same,
    /// The device or the file does not name its build.
    Unproven,
}

/// The bytes of the firmware file at `path`, not looked at yet.
///
/// # Errors
///
/// When it cannot be read or is larger than [`FILE_MAX`].
#[cfg(not(target_arch = "wasm32"))]
pub fn bytes_of(path: &std::path::Path) -> Result<Vec<u8>, FirmwareError> {
    use std::io::Read as _;

    let file = std::fs::File::open(path).map_err(FirmwareError::Io)?;
    let mut elf = Vec::new();
    file.take(FILE_MAX.get() + 1).read_to_end(&mut elf).map_err(FirmwareError::Io)?;
    if elf.len() as u64 > FILE_MAX.get() {
        return Err(FirmwareError::TooLarge);
    }
    Ok(elf)
}

/// What the file at `path` is called.
#[cfg(not(target_arch = "wasm32"))]
pub fn name_of(path: &std::path::Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// An opened firmware file.
#[derive(Debug)]
pub struct Firmware {
    name: String,
    build_id: Vec<u8>,
    table: Table,
}

impl Firmware {
    /// Opens the file at `path`.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is no firmware file with a defmt log.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &std::path::Path) -> Result<Self, FirmwareError> {
        let elf = bytes_of(path)?;
        Self::parse(&name_of(path), &elf)
    }

    /// The firmware of the file `name` that holds `elf`.
    ///
    /// # Errors
    ///
    /// When it is no firmware file with a defmt log.
    pub fn parse(name: &str, elf: &[u8]) -> Result<Self, FirmwareError> {
        if elf.len() as u64 > FILE_MAX.get() {
            return Err(FirmwareError::TooLarge);
        }
        let file = object::File::parse(elf).map_err(|error| FirmwareError::Unreadable(error.into()))?;
        let table = Table::of(&file).map_err(|error| match error {
            TableError::NoLog => FirmwareError::NoLog,
            error => FirmwareError::Unreadable(error),
        })?;
        let build_id = file.build_id().map_err(|error| FirmwareError::Unreadable(error.into()))?;
        Ok(Self {
            name: name.to_owned(),
            build_id: build_id.unwrap_or_default().to_vec(),
            table,
        })
    }

    /// The file's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The build it is of; `None` when it does not say.
    pub fn build_id(&self) -> Option<BuildId> {
        BuildId::of(&self.build_id)
    }

    /// Whether it is the file of the firmware that said `info`.
    ///
    /// # Errors
    ///
    /// When it is not: lines read with it would be wrong.
    pub fn fits(&self, info: &DefmtInfoOwned) -> Result<Fit, FirmwareError> {
        match (info.encoding, self.table.encoding()) {
            (DefmtEncoding::Raw, Encoding::Raw) | (DefmtEncoding::Rzcobs, Encoding::Rzcobs) => {}
            _ => return Err(FirmwareError::OtherEncoding),
        }
        if info.build_id.is_empty() || self.build_id.is_empty() {
            Ok(Fit::Unproven)
        } else if info.build_id.as_slice() == self.build_id.as_slice() {
            Ok(Fit::Same)
        } else {
            Err(FirmwareError::OtherBuild)
        }
    }

    /// The lines of `bytes`, whole frames as the device sent them: each with the time it gives itself.
    pub fn read(&self, bytes: &[u8]) -> Vec<(Option<String>, What)> {
        match self.table.encoding() {
            Encoding::Rzcobs => {
                let frames = bytes.split(|byte| *byte == 0).filter(|frame| !frame.is_empty());
                frames.map(|encoded| self.read_encoded(encoded)).collect()
            }
            Encoding::Raw => self.read_raw(bytes),
        }
    }

    fn read_encoded(&self, encoded: &[u8]) -> (Option<String>, What) {
        let bytes = |unread: Unread| (None, What::bytes(encoded, Some(unread.why())));
        let Some(frame) = rzcobs::decode(encoded) else {
            return bytes(Unread::Cut);
        };
        decode::frame(&self.table, &frame).and_then(|(frame, _)| self.line(&frame)).unwrap_or_else(bytes)
    }

    /// Raw frames say nowhere how long they are: after one that cannot be read, the rest is bytes too.
    fn read_raw(&self, bytes: &[u8]) -> Vec<(Option<String>, What)> {
        let mut lines = Vec::new();
        let mut left = bytes;
        while !left.is_empty() {
            let (line, rest) = match decode::frame(&self.table, left) {
                Ok((frame, rest)) => (self.line(&frame), rest),
                Err(unread) => (Err(unread), [].as_slice()),
            };
            let own = left.strip_suffix(rest).unwrap_or(left);
            lines.push(line.unwrap_or_else(|unread| (None, What::bytes(own, Some(unread.why())))));
            left = rest;
        }
        lines
    }

    fn line(&self, frame: &Frame<'_>) -> Result<(Option<String>, What), Unread> {
        let time = frame.time.as_ref().map(|time| show::text(&self.table, time)).transpose()?;
        Ok((
            time,
            What::Message {
                level: frame.level,
                text: show::text(&self.table, &frame.message)?,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Firmware, FirmwareError, Fit};
    use crate::fixture::elf;
    use crate::lines::{Level, What};
    use wire_weaver::prelude::MaxLen;
    use ww_log::{DefmtEncoding, DefmtInfoOwned};

    const ENTRIES: &[(&str, &str)] = &[
        ("defmt_info", "sample {=u32}"),
        ("defmt_info", "at {=u64:iso8601ms}"),
        ("defmt_error", "value {=?}"),
        ("defmt_prim", "{=u8}"),
    ];

    fn firmware(encoding: &str, entries: &[(&str, &str)]) -> Firmware {
        let elf = elf(&[7; 20], encoding, entries).expect("the file is written");
        Firmware::parse("app.elf", &elf).expect("the file is read")
    }

    fn info(encoding: DefmtEncoding, build_id: &[u8]) -> DefmtInfoOwned {
        DefmtInfoOwned {
            encoding,
            build_id: MaxLen::new(build_id.to_vec()).expect("a short build id"),
        }
    }

    fn message(level: Level, text: &str) -> What {
        What::Message { level: Some(level), text: text.to_owned() }
    }

    /// The one line of `bytes`, without its time.
    fn read(bytes: &[u8]) -> Vec<What> {
        firmware("raw", ENTRIES).read(bytes).into_iter().map(|(_, what)| what).collect()
    }

    #[test]
    fn raw_frames_are_read_one_after_the_other() {
        let lines = read(&[1, 0, 10, 0, 0, 0, 3, 0, 4, 0, 7]);
        assert_eq!(lines, [message(Level::Info, "sample 10"), message(Level::Error, "value 7")]);
    }

    #[test]
    fn an_encoded_frame_is_read_and_a_broken_one_costs_only_itself() {
        let firmware = firmware("rzcobs", ENTRIES);
        let lines = firmware.read(&[10, 0x7a, 0, 1, 10, 0x7a, 0]);
        let cut = What::Bytes { hex: "0a 7a".to_owned(), why: Some("the frame is cut") };
        assert_eq!(lines, [(None, cut), (None, message(Level::Info, "sample 10"))]);
    }

    #[test]
    fn a_frame_carries_its_own_time() {
        let entries = [("defmt_info", "up"), ("defmt_timestamp", "{=u8}")];
        assert_eq!(firmware("raw", &entries).read(&[1, 0, 9]), [(Some("9".to_owned()), message(Level::Info, "up"))]);
    }

    #[test]
    fn a_cut_or_unknown_frame_is_its_bytes_and_the_reason() {
        assert_eq!(read(&[1, 0, 10]), [What::Bytes { hex: "01 00 0a".to_owned(), why: Some("the frame is cut") }]);
        let why = Some("the firmware file does not know this frame");
        assert_eq!(read(&[99, 0]), [What::Bytes { hex: "63 00".to_owned(), why }]);
    }

    #[test]
    fn only_the_file_of_the_devices_build_fits() {
        let firmware = firmware("raw", ENTRIES);
        assert!(matches!(firmware.fits(&info(DefmtEncoding::Raw, &[7; 20])), Ok(Fit::Same)));
        assert!(matches!(firmware.fits(&info(DefmtEncoding::Raw, &[])), Ok(Fit::Unproven)));
        assert!(matches!(firmware.fits(&info(DefmtEncoding::Raw, &[8; 20])), Err(FirmwareError::OtherBuild)));
        assert!(matches!(firmware.fits(&info(DefmtEncoding::Rzcobs, &[7; 20])), Err(FirmwareError::OtherEncoding)));
    }

    #[test]
    fn a_file_that_is_no_firmware_is_refused() {
        assert!(matches!(Firmware::parse("a.txt", b"hello"), Err(FirmwareError::Unreadable(_))));
    }
}

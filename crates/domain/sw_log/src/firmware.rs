//! The file a firmware was built as: its table reads the frames of the log (LOG-1).
//!
//! The file and the frames come from outside. A frame is checked before it is decoded, and the decoder's panics are
//! caught, so a wrong file or a cut frame is an error of that frame alone.

use crate::lines::{Level, What};
use crate::rzcobs;
use defmt_decoder::{Encoding, Table};
use object::{Object as _, ObjectSection as _, ObjectSymbol as _};
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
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
    /// It is larger than [FILE_MAX].
    TooLarge,
    /// It is no firmware file, or one of a defmt this app does not know.
    Unreadable(Box<dyn std::error::Error + Send + Sync>),
    /// The decoder gave up on it.
    Broken,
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
            Self::Broken => f.write_str("The firmware file is broken."),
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
            Self::Unreadable(error) => Some(error.as_ref()),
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

/// Why a frame could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unread {
    Cut,
    Unknown,
    List,
    Broken,
}

impl Unread {
    fn why(self) -> &'static str {
        match self {
            Self::Cut => "the frame is cut",
            Self::Unknown => "the firmware file does not know this frame",
            Self::List => "holds a list the decoder cannot bound",
            Self::Broken => "the decoder gave up on this frame",
        }
    }
}

/// An opened firmware file.
#[derive(Debug)]
pub struct Firmware {
    name: String,
    build_id: Vec<u8>,
    table: Table,
    formats: Formats,
}

impl Firmware {
    /// Opens the file at `path`.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is no firmware file with a defmt log.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &std::path::Path) -> Result<Self, FirmwareError> {
        use std::io::Read as _;

        let file = std::fs::File::open(path).map_err(FirmwareError::Io)?;
        let mut elf = Vec::new();
        file.take(FILE_MAX.get() + 1).read_to_end(&mut elf).map_err(FirmwareError::Io)?;
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self::parse(&name.to_string_lossy(), &elf)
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
        let parsed = catch_unwind(AssertUnwindSafe(|| -> Result<Self, FirmwareError> {
            let table = Table::parse(elf).map_err(|error| FirmwareError::Unreadable(error.into()))?;
            let table = table.ok_or(FirmwareError::NoLog)?;
            let file = object::File::parse(elf).map_err(|error| FirmwareError::Unreadable(error.into()))?;
            let build_id = file.build_id().map_err(|error| FirmwareError::Unreadable(error.into()))?;
            let build_id = build_id.unwrap_or_default().to_vec();
            Ok(Self {
                name: name.to_owned(),
                build_id,
                table,
                formats: Formats::of(&file),
            })
        }));
        parsed.unwrap_or(Err(FirmwareError::Broken))
    }

    /// The file's name.
    pub fn name(&self) -> &str {
        &self.name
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
            _ => self.read_raw(bytes),
        }
    }

    fn read_encoded(&self, encoded: &[u8]) -> (Option<String>, What) {
        let read = rzcobs::decode(encoded).ok_or(Unread::Cut).and_then(|frame| self.read_one(&frame));
        read.map_or_else(|unread| (None, What::bytes(encoded, Some(unread.why()))), |(line, _)| line)
    }

    /// Raw frames say nowhere how long they are: after one that cannot be read, the rest is bytes too.
    fn read_raw(&self, bytes: &[u8]) -> Vec<(Option<String>, What)> {
        let mut lines = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            match self.read_one(rest) {
                Ok((line, used)) => {
                    lines.push(line);
                    rest = rest.get(used.max(1)..).unwrap_or_default();
                }
                Err(unread) => {
                    lines.push((None, What::bytes(rest, Some(unread.why()))));
                    break;
                }
            }
        }
        lines
    }

    /// The line of the frame `bytes` starts with, and how many bytes it took.
    fn read_one(&self, bytes: &[u8]) -> Result<((Option<String>, What), usize), Unread> {
        if self.formats.may_hold_list(bytes) {
            return Err(Unread::List);
        }
        let read = catch_unwind(AssertUnwindSafe(|| -> Result<_, Unread> {
            let (frame, used) = self.table.decode(bytes).map_err(|error| match error {
                defmt_decoder::DecodeError::UnexpectedEof => Unread::Cut,
                defmt_decoder::DecodeError::Malformed => Unread::Unknown,
            })?;
            let time = frame.display_timestamp().map(|time| time.to_string());
            let level = frame.level().and_then(|level| Level::named(level.as_str()));
            Ok(((time, What::Message { level, text: frame.display_message().to_string() }), used))
        }));
        read.unwrap_or(Err(Unread::Broken))
    }
}

/// What the format strings of a firmware file hold, by the index a frame names them with.
///
/// The decoder makes room for a list of formats (`{=[?]}`) by the length the frame gives, up to 4 294 967 295 elements,
/// before it reads one: a broken frame would end the app. So a frame that may hold such a list is never decoded.
#[derive(Debug, Default)]
struct Formats {
    /// Those with a place for another format.
    nests: BTreeSet<u16>,
    /// Those with a list.
    lists: BTreeSet<u16>,
    /// The format of the time at the start of each frame.
    time: String,
}

impl Formats {
    /// Those of `file`. A symbol of the defmt sections is JSON, and its address is the index.
    fn of(file: &object::File<'_>) -> Self {
        let is_defmt = |name: &str| name == ".defmt" || name.starts_with(".defmt.");
        let sections = file.sections().filter(|section| section.name().is_ok_and(is_defmt));
        let sections: Vec<_> = sections.map(|section| section.index()).collect();
        let mut formats = Self::default();
        for symbol in file.symbols() {
            if !symbol.section_index().is_some_and(|section| sections.contains(&section)) {
                continue;
            }
            let Some((tag, format)) = symbol.name().ok().and_then(tag_and_data) else {
                continue;
            };
            if tag == "defmt_timestamp" {
                formats.time = format;
            } else if let Ok(index) = u16::try_from(symbol.address()) {
                formats.add(index, &format);
            }
        }
        formats
    }

    fn add(&mut self, index: u16, format: &str) {
        if has_list(format) {
            self.lists.insert(index);
        }
        if has_format(format) {
            self.nests.insert(index);
        }
    }

    /// Whether the decoder could meet a list in the frame at the start of `bytes`.
    ///
    /// A format inside another (`{=?}`) is named in the frame by its index, at any depth: a struct with a list in a
    /// struct too. So where one is possible, the index of any list anywhere in the bytes counts, which now and then is
    /// a number that only looks like it.
    fn may_hold_list(&self, bytes: &[u8]) -> bool {
        let Some((index, rest)) = bytes.split_first_chunk::<2>() else {
            return false;
        };
        let index = u16::from_le_bytes(*index);
        if self.lists.contains(&index) || has_list(&self.time) {
            return true;
        }
        let names_list = |pair: &[u8]| matches!(pair, [low, high] if self.lists.contains(&u16::from_le_bytes([*low, *high])));
        (self.nests.contains(&index) || has_format(&self.time)) && rest.windows(2).any(names_list)
    }
}

/// The tag and the text of the defmt symbol `name`.
fn tag_and_data(name: &str) -> Option<(String, String)> {
    let symbol: serde_json::Value = serde_json::from_str(name).ok()?;
    let part = |key: &str| symbol.get(key)?.as_str().map(str::to_owned);
    Some((part("tag")?, part("data")?))
}

/// Whether `format` has a list of formats: `{=[?]}` or `{=[?;3]}`.
fn has_list(format: &str) -> bool {
    format.contains("=[?")
}

/// Whether `format` has a place for another format: `{}`, `{=?}` or a sequence.
fn has_format(format: &str) -> bool {
    format.split('{').skip(1).any(|place| {
        let place = place.split(['}', ':']).next().unwrap_or_default();
        place.split_once('=').is_none_or(|(_, kind)| kind == "?" || kind == "__internal_FormatSequence")
    })
}

#[cfg(test)]
mod tests {
    use super::{Firmware, FirmwareError, Fit, has_format, has_list};
    use crate::fixture::elf;
    use crate::lines::{Level, What};
    use wire_weaver::prelude::MaxLen;
    use ww_log::{DefmtEncoding, DefmtInfoOwned};

    const ENTRIES: &[(&str, &str)] = &[
        ("defmt_info", "sample {=u32}"),
        ("defmt_warn", "list {=[?]}"),
        ("defmt_error", "value {=?}"),
        ("defmt_prim", "{=u8}"),
        ("defmt_prim", "{=[?]}"),
        ("defmt_info", "at {=u64:iso8601ms}"),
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
    fn a_list_of_any_length_never_reaches_the_decoder() {
        let why = Some("holds a list the decoder cannot bound");
        let max = u32::MAX.to_le_bytes();
        let list = [&[2, 0][..], &max, &[4, 0]].concat();
        assert!(matches!(read(&list).as_slice(), [What::Bytes { why: said, .. }] if *said == why));
        let nested = [&[3, 0, 5, 0][..], &max, &[4, 0]].concat();
        assert!(matches!(read(&nested).as_slice(), [What::Bytes { why: said, .. }] if *said == why));
    }

    #[test]
    fn a_list_in_a_derived_type_is_found_at_any_depth() {
        let entries = [
            ("defmt_info", "got {=?}"),
            ("defmt_derived", "Outer {{ inner: {=?} }}"),
            ("defmt_derived", "Reading {{ at: {=u8}, list: {=[?]} }}"),
            ("defmt_derived", "Idle|Busy {{ list: {=[?]} }}"),
            ("defmt_derived", "Plain {{ at: {=u8} }}"),
        ];
        let firmware = firmware("raw", &entries);
        let refused = |frame: &[u8]| {
            let bytes = [frame, &u32::MAX.to_le_bytes(), &[5, 0]].concat();
            let why = Some("holds a list the decoder cannot bound");
            assert!(matches!(firmware.read(&bytes).as_slice(), [(None, What::Bytes { why: said, .. })] if *said == why));
        };
        refused(&[1, 0, 3, 0, 9]);
        refused(&[1, 0, 2, 0, 3, 0, 9]);
        refused(&[1, 0, 4, 0, 1]);
        let plain = message(Level::Info, "got Outer { inner: Plain { at: 9 } }");
        assert_eq!(firmware.read(&[1, 0, 2, 0, 5, 0, 9]), [(None, plain)], "one without a list is read");
    }

    #[test]
    fn a_panic_of_the_decoder_is_an_error_of_that_frame() {
        let frame = [&[6, 0][..], &u64::MAX.to_le_bytes()].concat();
        let why = Some("the decoder gave up on this frame");
        assert!(matches!(read(&frame).as_slice(), [What::Bytes { why: said, .. }] if *said == why));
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

    #[test]
    fn places_for_formats_are_found() {
        assert!(has_list("a {=[?]} b") && has_list("{0=[?;3]}") && !has_list("{=[u8]}"));
        assert!(has_format("{}") && has_format("{=?}") && has_format("{:x=1}") && has_format("{=__internal_FormatSequence}"));
        assert!(!has_format("plain") && !has_format("{=u32:x} {1=str}"));
    }
}

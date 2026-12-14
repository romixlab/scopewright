//! The saved transaction lists: one JSON file per I2C bus in the library's I2C folder, written whole or not at all.
//!
//! A file is named after its bus, `pw0.i2c[0].json`, and reads as a person would write it down:
//! `{"format": "scopewright-i2c-list", "version": 1, "transactions": [{"name": "WHO_AM_I", "addr": "0x68",
//! "write": "75", "read": 1}]}`. A transaction with `write` and no `read` is a write, with `read` and no `write` a
//! read, with both a write-read.

use crate::text::{TextError, address_text, bytes_text, parse_address, parse_bytes};
use core::fmt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use sw_library_api::{
    I2C_LISTS_MAX, I2C_TRANSACTIONS_MAX, I2C_WRITE_MAX, I2C_WRITE_READ_MAX, I2cListOwned, I2cTransactionKindOwned, I2cTransactionOwned,
    NAME_MAX,
};
use ww_api::prelude::*;
use ww_si::Bytes;

/// What a list file names its format.
const FORMAT: &str = "scopewright-i2c-list";
/// The version of the format written.
const FORMAT_VERSION: u32 = 1;
/// The extension of a list file.
const EXTENSION: &str = "json";
/// Most bytes of a list file read.
const FILE_MAX: Bytes<u64> = Bytes::new(256 * 1024);
/// Most entries of the folder looked at for the buses.
const ENTRIES_SCANNED_MAX: usize = 4 * I2C_LISTS_MAX;
/// Longest role, in bytes.
pub const ROLE_MAX: usize = 32;
/// Longest bus path, in bytes.
pub const PATH_MAX: usize = 128;

/// An I2C bus a list is saved for: a device's role and the bus's path in its API.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bus {
    role: String,
    path: String,
}

impl Bus {
    /// The bus at `path` ("i2c\[0\]") of the device of `role` ("pw0").
    ///
    /// # Errors
    ///
    /// [ShelfError::BadBus] for a role with anything but letters, digits, `-` and `_`, or a path with anything but
    /// those, `.`, `[` and `]`, or for either empty or too long.
    pub fn new(role: &str, path: &str) -> Result<Self, ShelfError> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let role_ok = (1..=ROLE_MAX).contains(&role.len()) && role.chars().all(plain);
        let path_ok = (1..=PATH_MAX).contains(&path.len())
            && path.chars().all(|c| plain(c) || matches!(c, '.' | '[' | ']'))
            && !path.starts_with('.');
        if !role_ok || !path_ok {
            return Err(ShelfError::BadBus);
        }
        Ok(Self { role: role.to_owned(), path: path.to_owned() })
    }

    /// The device's role.
    pub fn role(&self) -> &str {
        &self.role
    }

    /// The bus's path in the device's API.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Why a list could not be read or saved.
#[derive(Debug)]
pub enum ShelfError {
    /// The role or path names no bus a list can be saved for.
    BadBus,
    /// The folder or a file could not be read or written.
    Io(io::Error),
    /// A file is no list this version reads.
    NotAList(String),
    /// More transactions than a list holds.
    TooMany,
}

impl fmt::Display for ShelfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadBus => f.write_str("no I2C bus a list can be saved for"),
            Self::Io(e) => write!(f, "the I2C list could not be read or written: {e}"),
            Self::NotAList(why) => write!(f, "the file is no I2C list: {why}"),
            Self::TooMany => write!(f, "a list holds at most {I2C_TRANSACTIONS_MAX} transactions"),
        }
    }
}

impl std::error::Error for ShelfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::BadBus | Self::NotAList(_) | Self::TooMany => None,
        }
    }
}

/// A list file as JSON.
#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    transactions: Vec<Saved>,
}

/// A transaction as a list file holds it.
#[derive(Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    name: String,
    addr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    write: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read: Option<u16>,
}

impl Saved {
    fn of(transaction: &I2cTransactionOwned) -> Self {
        let (write, read) = match &transaction.kind {
            I2cTransactionKindOwned::Write { data } => (Some(bytes_text(data)), None),
            I2cTransactionKindOwned::Read { len } => (None, Some(len.get())),
            I2cTransactionKindOwned::WriteRead { write, len } => (Some(bytes_text(write)), Some(len.get())),
            I2cTransactionKindOwned::Unknown(_) => (None, None),
        };
        Self {
            name: transaction.name.to_string(),
            addr: address_text(transaction.addr),
            write,
            read,
        }
    }

    fn transaction(&self) -> Result<I2cTransactionOwned, ShelfError> {
        let bad = |e: TextError| ShelfError::NotAList(e.to_string());
        let addr = parse_address(&self.addr).map_err(bad)?;
        let kind = match (&self.write, self.read) {
            (Some(write), None) => I2cTransactionKindOwned::Write { data: bytes::<I2C_WRITE_MAX>(write)? },
            (None, Some(len)) => I2cTransactionKindOwned::Read { len: Bytes::new(len) },
            (Some(write), Some(len)) => {
                I2cTransactionKindOwned::WriteRead { write: bytes::<I2C_WRITE_READ_MAX>(write)?, len: Bytes::new(len) }
            }
            (None, None) => return Err(ShelfError::NotAList(String::from("a transaction writes or reads"))),
        };
        let name = MaxLen::new(self.name.clone()).map_err(|_| ShelfError::NotAList(format!("a name is at most {NAME_MAX} bytes")))?;
        Ok(I2cTransactionOwned { name, addr, kind })
    }
}

/// The bytes `text` names, at most `MAX`.
fn bytes<const MAX: usize>(text: &str) -> Result<MaxLen<Vec<u8>, MAX>, ShelfError> {
    let data = parse_bytes(text, MAX).map_err(|e| ShelfError::NotAList(e.to_string()))?;
    MaxLen::new(data).map_err(|_| ShelfError::NotAList(format!("at most {MAX} bytes")))
}

/// The saved lists in one folder.
#[derive(Clone, Debug)]
pub struct Shelf {
    folder: PathBuf,
}

impl Shelf {
    /// The lists saved in `folder`, made on the first save.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The buses with a saved list, sorted, at most [I2C_LISTS_MAX]; files of no bus are left out.
    ///
    /// # Errors
    ///
    /// [ShelfError::Io] when the folder cannot be read.
    pub fn buses(&self) -> Result<Vec<Bus>, ShelfError> {
        let entries = match fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(ShelfError::Io(e)),
        };
        let mut buses = Vec::new();
        for entry in entries.take(ENTRIES_SCANNED_MAX) {
            let name = entry.map_err(ShelfError::Io)?.file_name();
            let bus = name.to_str().and_then(|name| name.strip_suffix(EXTENSION)?.strip_suffix('.')?.split_once('.'));
            if let Some(Ok(bus)) = bus.map(|(role, path)| Bus::new(role, path)) {
                buses.push(bus);
            }
        }
        buses.sort();
        buses.truncate(I2C_LISTS_MAX);
        Ok(buses)
    }

    /// The list saved for `bus`; empty when none was.
    ///
    /// # Errors
    ///
    /// [ShelfError::Io] for a file that cannot be read, [ShelfError::NotAList] for one that is no list.
    pub fn read(&self, bus: &Bus) -> Result<I2cListOwned, ShelfError> {
        let file = match fs::File::open(self.file(bus)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(I2cListOwned { transactions: MaxLen::default() }),
            Err(e) => return Err(ShelfError::Io(e)),
        };
        let mut text = Vec::new();
        file.take(FILE_MAX.get() + 1).read_to_end(&mut text).map_err(ShelfError::Io)?;
        if text.len() as u64 > FILE_MAX.get() {
            return Err(ShelfError::NotAList(format!("longer than {} bytes", FILE_MAX.get())));
        }
        let file: File = serde_json::from_slice(&text).map_err(|e| ShelfError::NotAList(e.to_string()))?;
        if file.format != FORMAT || file.version != FORMAT_VERSION {
            return Err(ShelfError::NotAList(format!("{} version {}", file.format, file.version)));
        }
        let transactions: Vec<_> = file.transactions.iter().map(Saved::transaction).collect::<Result<_, _>>()?;
        let transactions = MaxLen::new(transactions).map_err(|_| ShelfError::TooMany)?;
        Ok(I2cListOwned { transactions })
    }

    /// Saves `list` for `bus` over the list saved before; an empty list deletes the file.
    ///
    /// # Errors
    ///
    /// [ShelfError::Io] when the file cannot be written or deleted.
    pub fn save(&self, bus: &Bus, list: &I2cListOwned) -> Result<(), ShelfError> {
        if list.transactions.is_empty() {
            return match fs::remove_file(self.file(bus)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(ShelfError::Io(e)),
                _ => Ok(()),
            };
        }
        let file = File {
            format: FORMAT.to_owned(),
            version: FORMAT_VERSION,
            transactions: list.transactions.iter().map(Saved::of).collect(),
        };
        let mut text = serde_json::to_vec_pretty(&file).map_err(|e| ShelfError::NotAList(e.to_string()))?;
        text.push(b'\n');
        fs::create_dir_all(&self.folder).map_err(ShelfError::Io)?;
        let mut aside = tempfile::Builder::new().prefix(".").tempfile_in(&self.folder).map_err(ShelfError::Io)?;
        aside.write_all(&text).map_err(ShelfError::Io)?;
        aside.as_file().sync_all().map_err(ShelfError::Io)?;
        aside.persist(self.file(bus)).map_err(|e| ShelfError::Io(e.error))?;
        Ok(())
    }

    /// The file of the list of `bus`.
    fn file(&self, bus: &Bus) -> PathBuf {
        self.folder.join(format!("{}.{}.{EXTENSION}", bus.role, bus.path))
    }
}

#[cfg(test)]
mod tests {
    use super::{Bus, Shelf, ShelfError};
    use sw_library_api::{I2cListOwned, I2cTransactionKindOwned, I2cTransactionOwned};
    use ww_api::prelude::*;
    use ww_i2c::I2cAddress;
    use ww_si::Bytes;

    fn transaction(name: &str, addr: u8, kind: I2cTransactionKindOwned) -> I2cTransactionOwned {
        let addr = I2cAddress::seven(addr).expect("7-bit");
        I2cTransactionOwned { name: MaxLen::new(name.to_owned()).expect("short"), addr, kind }
    }

    fn list() -> I2cListOwned {
        let write = MaxLen::new(vec![0x6B, 0x00]).expect("short");
        let register = MaxLen::new(vec![0x75]).expect("short");
        let transactions = vec![
            transaction("wake", 0x68, I2cTransactionKindOwned::Write { data: write }),
            transaction("WHO_AM_I", 0x68, I2cTransactionKindOwned::WriteRead { write: register, len: Bytes::new(1) }),
            transaction("", 0x50, I2cTransactionKindOwned::Read { len: Bytes::new(16) }),
        ];
        I2cListOwned { transactions: MaxLen::new(transactions).expect("short") }
    }

    #[test]
    fn a_list_reads_back_as_saved_and_an_empty_one_deletes_it() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let shelf = Shelf::new(dir.path().join("i2c"));
        let bus = Bus::new("pw0", "i2c[0]").expect("a bus");
        assert!(shelf.read(&bus).expect("none saved").transactions.is_empty());
        shelf.save(&bus, &list()).expect("saved");
        assert_eq!(shelf.read(&bus).expect("read"), list());
        assert_eq!(shelf.buses().expect("listed"), [bus.clone()]);
        let text = std::fs::read_to_string(dir.path().join("i2c/pw0.i2c[0].json")).expect("the file");
        assert!(text.contains(r#""addr": "0x68""#) && text.contains(r#""write": "75""#), "{text}");
        shelf.save(&bus, &I2cListOwned { transactions: MaxLen::default() }).expect("deleted");
        assert!(shelf.buses().expect("listed").is_empty());
    }

    #[test]
    fn a_bus_is_a_plain_role_and_path() {
        assert!(Bus::new("pw0", "sensors.i2c[1]").is_ok());
        for (role, path) in [("", "i2c[0]"), ("pw/0", "i2c[0]"), ("pw0", "../x"), ("pw0", ".i2c"), ("pw0", "")] {
            assert!(matches!(Bus::new(role, path), Err(ShelfError::BadBus)), "{role} {path}");
        }
    }

    #[test]
    fn a_file_of_another_format_is_no_list() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let shelf = Shelf::new(dir.path().to_owned());
        let bus = Bus::new("pw0", "i2c[0]").expect("a bus");
        std::fs::write(dir.path().join("pw0.i2c[0].json"), r#"{"format": "x", "version": 1, "transactions": []}"#).expect("written");
        assert!(matches!(shelf.read(&bus), Err(ShelfError::NotAList(_))));
        std::fs::write(
            dir.path().join("pw0.i2c[0].json"),
            r#"{"format": "scopewright-i2c-list", "version": 1, "transactions": [{"addr": "0x50"}]}"#,
        )
        .expect("written");
        assert!(matches!(shelf.read(&bus), Err(ShelfError::NotAList(_))), "neither writes nor reads");
    }
}

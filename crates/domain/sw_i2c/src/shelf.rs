//! The saved transaction lists: one JSON file per I2C bus in the library's I2C folder, written whole or not at all.
//!
//! A file is named after its bus, `pw0.i2c[0].json`, and reads as a person would write it down:
//! `{"format": "scopewright-i2c-list", "version": 1, "transactions": [{"name": "WHO_AM_I", "addr": "0x68",
//! "write": "75", "read": 1}]}`.

use crate::names::Bus;
use crate::saved::Saved;
use core::fmt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use sw_library_api::{I2C_LISTS_MAX, I2C_TRANSACTIONS_MAX, I2cListOwned};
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
/// Why a list could not be read or saved.
#[derive(Debug)]
pub enum ShelfError {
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
            Self::NotAList(_) | Self::TooMany => None,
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
        let transactions: Vec<_> = file
            .transactions
            .iter()
            .map(Saved::transaction)
            .collect::<Result<_, _>>()
            .map_err(|e| ShelfError::NotAList(e.to_string()))?;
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
        self.folder.join(format!("{}.{}.{EXTENSION}", bus.role(), bus.path()))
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

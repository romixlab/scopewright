//! An opened firmware file with where it was found, and what kept a search from looking everywhere.

use crate::firmware::{Firmware, FirmwareError};
use std::path::PathBuf;
use std::sync::Arc;
use std::{fmt, io};

/// Where a firmware file was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// In what the variable `WW_ELF_PATH` names.
    Variable,
    /// In a folder that ww's settings name under `[elf] dirs`.
    Configured,
    /// In the cache of firmware files.
    Cache,
    /// In a release of the vendor, at this site.
    Release(String),
    /// The person opened it.
    Picked,
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Variable => f.write_str("Found through WW_ELF_PATH"),
            Self::Configured => f.write_str("Found in a folder of ww's settings"),
            Self::Cache => f.write_str("Found in the cache of firmware files"),
            Self::Release(site) => write!(f, "From the release on {site}"),
            Self::Picked => f.write_str("Opened by hand"),
        }
    }
}

/// A firmware file that reads the log of a device.
#[derive(Debug)]
pub struct Opened {
    /// The file.
    pub firmware: Arc<Firmware>,
    /// Where it was found.
    pub origin: Origin,
    /// Where it is on this PC; `None` when it is not kept there.
    pub path: Option<PathBuf>,
}

/// What a search for a firmware file could not do.
#[derive(Debug)]
pub enum Problem {
    /// ww's settings cannot be read, so their folders were not looked at.
    Settings {
        /// The file of the settings.
        path: PathBuf,
        /// Why.
        source: SettingsError,
    },
    /// More files and folders are named than are looked at.
    TooManyPlaces {
        /// The first that was left out.
        from: PathBuf,
    },
    /// A file or folder that is named cannot be read.
    Unreadable {
        /// Where it is.
        path: PathBuf,
        /// Why.
        source: io::Error,
    },
    /// A folder has more files than are looked at.
    TooManyFiles {
        /// The folder.
        folder: PathBuf,
    },
    /// A file has the device's build id or its name, and does not read its log.
    Unfit {
        /// The file.
        path: PathBuf,
        /// Why.
        source: FirmwareError,
    },
}

/// Why ww's settings cannot be read.
#[derive(Debug)]
pub enum SettingsError {
    /// The file cannot be read.
    Io(io::Error),
    /// It is larger than settings are.
    TooLarge,
    /// It is not written as settings are, as the text says.
    Unreadable(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::TooLarge => f.write_str("it is too large"),
            Self::Unreadable(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::TooLarge | Self::Unreadable(_) => None,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Settings { path, source } => {
                write!(f, "The folders of {} were not searched: {source}", path.display())
            }
            Self::TooManyPlaces { from } => {
                write!(f, "Too many folders are named: the search stopped before {}.", from.display())
            }
            Self::Unreadable { path, source } => write!(f, "{} was not searched: {source}", path.display()),
            Self::TooManyFiles { folder } => {
                write!(f, "{} has too many files: the search stopped there before its end.", folder.display())
            }
            Self::Unfit { path, source } => write!(f, "{} is not used: {source}", path.display()),
        }
    }
}

impl std::error::Error for Problem {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Settings { source, .. } => Some(source),
            Self::Unreadable { source, .. } => Some(source),
            Self::Unfit { source, .. } => Some(source),
            Self::TooManyPlaces { .. } | Self::TooManyFiles { .. } => None,
        }
    }
}

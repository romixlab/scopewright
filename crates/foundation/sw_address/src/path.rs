//! Which path in a link may be opened at all, told from its text alone.
//!
//! A path that only names a server already sends the person's login there on Windows, so it is refused before anything
//! looks at it. What the text cannot tell, such as a drive letter that stands for a server, the app checks as it opens.

use crate::words::is_seen;
use alloc::vec::Vec;
use core::fmt;
use sw_api_types::PROJECT_PATH_MAX;

/// The end of a project file's name.
const EXTENSION: &str = ".wwt";

/// Folders of Unix that hold devices and the kernel's files.
const UNIX_DEVICES: [&str; 3] = ["dev", "proc", "sys"];

/// Names that Windows takes for a device in any folder, with any extension.
const WINDOWS_DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// The system whose paths are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Linux and macOS.
    Unix,
    /// Windows.
    Windows,
}

impl System {
    /// The system this program was built for.
    pub const HERE: Self = if cfg!(windows) { Self::Windows } else { Self::Unix };
}

/// Why a path in a link is not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRefused {
    /// Longer than a project's path can be.
    TooLong,
    /// It has characters that are not seen.
    Hidden,
    /// It leads to another computer.
    Network,
    /// It leads to a device or a pipe.
    Device,
    /// It does not start at the root of this system.
    NotWhole,
    /// It has a step up or to the same folder.
    Steps,
    /// It names a hidden part of a file.
    Stream,
    /// It is no project file.
    NoProject,
}

impl fmt::Display for PathRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "its path is too long",
            Self::Hidden => "its path has characters that are not seen",
            Self::Network => "its path leads to another computer",
            Self::Device => "its path leads to a device or a pipe",
            Self::NotWhole => "its path is not a whole path of this system",
            Self::Steps => "its path has a step such as \"..\"",
            Self::Stream => "its path names a hidden part of a file",
            Self::NoProject => "its path is no project file (.wwt)",
        })
    }
}

impl core::error::Error for PathRefused {}

/// Whether the path `path` of a link may be opened on `system`, once the person agrees. It touches no disk.
///
/// # Errors
///
/// [PathRefused], why it may never be.
pub fn check_path(path: &str, system: System) -> Result<(), PathRefused> {
    if path.len() > PROJECT_PATH_MAX {
        return Err(PathRefused::TooLong);
    }
    if !path.chars().all(is_seen) {
        return Err(PathRefused::Hidden);
    }
    check_start(path)?;
    let names = match system {
        System::Unix => unix_names(path)?,
        System::Windows => windows_names(path)?,
    };
    if names.iter().any(|name| matches!(*name, "." | "..")) {
        return Err(PathRefused::Steps);
    }
    let file = names.last().copied().unwrap_or_default();
    let (stem, end) = file.split_at_checked(file.len().saturating_sub(EXTENSION.len())).unwrap_or_default();
    if stem.is_empty() || !end.eq_ignore_ascii_case(EXTENSION) {
        return Err(PathRefused::NoProject);
    }
    Ok(())
}

/// The folders and the file of a path of Unix.
fn unix_names(path: &str) -> Result<Vec<&str>, PathRefused> {
    let names: Vec<&str> = path.strip_prefix('/').ok_or(PathRefused::NotWhole)?.split('/').collect();
    if names.first().is_some_and(|first| UNIX_DEVICES.contains(first)) {
        return Err(PathRefused::Device);
    }
    Ok(names)
}

/// The folders and the file of a path of Windows.
fn windows_names(path: &str) -> Result<Vec<&str>, PathRefused> {
    let names: Vec<&str> = after_drive(path).ok_or(PathRefused::NotWhole)?.split(['/', '\\']).collect();
    if names.iter().any(|name| name.contains(':')) {
        return Err(PathRefused::Stream);
    }
    if names.iter().any(|name| is_windows_device(name)) {
        return Err(PathRefused::Device);
    }
    Ok(names)
}

/// Refuses two slashes of either kind at the start: a server, or with `?` or `.` after them a device.
fn check_start(path: &str) -> Result<(), PathRefused> {
    let is_slash = |byte: &u8| matches!(byte, b'/' | b'\\');
    match path.as_bytes() {
        [a, b, b'?' | b'.', c, ..] if is_slash(a) && is_slash(b) && is_slash(c) => Err(PathRefused::Device),
        // the native form of the same on Windows
        [b'\\', b'?', b'?', b'\\', ..] => Err(PathRefused::Device),
        [a, b, ..] if is_slash(a) && is_slash(b) => Err(PathRefused::Network),
        _ => Ok(()),
    }
}

/// What follows `C:\` or `C:/`.
fn after_drive(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(|c: char| c.is_ascii_alphabetic())?.strip_prefix(':')?;
    rest.strip_prefix(['\\', '/'])
}

/// Whether Windows takes the file name `name` for a device: `nul.wwt` is one, as is `COM1 .wwt`.
fn is_windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let is_port = |port: &str| {
        let mut number = port.chars();
        matches!((number.next(), number.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
    };
    let port = stem
        .split_at_checked(3)
        .filter(|(kind, _)| ["COM", "LPT"].iter().any(|port| port.eq_ignore_ascii_case(kind)));
    WINDOWS_DEVICES.iter().any(|device| device.eq_ignore_ascii_case(stem)) || port.is_some_and(|(_, number)| is_port(number))
}

//! A device whose firmware speaks another version of WireWeaver or of its API than the app does (DEV-36).

use core::fmt;
use ww_api::prelude::*;

/// What two sides of a connection must speak alike.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpokenLayer {
    /// How messages are cut into packets.
    Framer,
    /// How a connection is set up and kept.
    Link,
    /// How values become bytes.
    WireFormat,
    /// How a device describes its API.
    ApiModel,
    /// The device's own API.
    Api,
}

/// A version one side speaks, as its layer counts versions.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpokenVersion {
    /// It was not told, or could not be read.
    Untold,
    /// A layer of WireWeaver, counted from 1.
    Generation {
        /// The generation.
        number: u8,
    },
    /// The wire version of an API: "w2.0".
    Wire {
        /// Versions of one line understand each other.
        line: u32,
        /// Counts the additions to the line.
        revision: u32,
    },
    /// A release: "0.5.0".
    Release {
        /// The first number.
        major: u32,
        /// The second number.
        minor: u32,
        /// The third number.
        patch: u32,
    },
}

/// Which side of a mismatch is older, so the one to update.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum OlderSide {
    /// The versions do not tell.
    Untold,
    /// The device's firmware.
    Firmware,
    /// This app.
    App,
}

/// Why this app and a device's firmware do not understand each other. Its `Display` says it to a person, with what to
/// do.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct FirmwareMismatch {
    /// What they speak differently.
    pub layer: SpokenLayer,
    /// The firmware's version of it.
    pub firmware: SpokenVersion,
    /// This app's version of it.
    pub app: SpokenVersion,
    /// Which of the two is older.
    pub older: OlderSide,
}

impl fmt::Display for SpokenLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Framer => "WireWeaver framer",
            Self::Link => "WireWeaver link",
            Self::WireFormat => "WireWeaver wire format",
            Self::ApiModel => "WireWeaver API description",
            Self::Api => "device's API",
            Self::Unknown(_) => "connection",
        })
    }
}

impl fmt::Display for SpokenVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Untold | Self::Unknown(_) => f.write_str("an unknown version"),
            Self::Generation { number } => write!(f, "version {number}"),
            Self::Wire { line, revision } => write!(f, "version w{line}.{revision}"),
            Self::Release { major, minor, patch } => write!(f, "version {major}.{minor}.{patch}"),
        }
    }
}

impl fmt::Display for FirmwareMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { layer, firmware, app, older } = self;
        write!(
            f,
            "This app and the device's firmware do not match: of the {layer}, the firmware speaks {firmware} and this app {app}. "
        )?;
        f.write_str(match older {
            OlderSide::Firmware => "The firmware is older: update the firmware, then connect again.",
            OlderSide::App => "This app is older: update the app, then connect again.",
            OlderSide::Untold | OlderSide::Unknown(_) => "Which is older is not known: update the firmware or the app, then connect again.",
        })
    }
}

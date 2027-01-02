//! Where the Log panel gets the firmware file that reads a device's log (LOG-1).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the firmware file of a device is found.
///
/// The section is used whole or not at all: one a project file sets, or one with a key or a value this version does
/// not know, is held, and nothing is fetched by itself then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct LogSettings {
    /// Fetch the released firmware file of a device over the network without a click, when no file on this PC is of
    /// its build. Only the person turns it on.
    pub fetch_firmware_files: bool,
}

//! How far an agent's or a tool's file paths reach (AI-9).

use crate::DataAsks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where an agent or a tool may read and write files; a person's own paths are always used as given.
///
/// An agent's relative path lies in the app's folder for the command: projects, sounds or layouts. The section is
/// used whole or not at all: one a project file sets, or one with a key or a value this version does not know, is
/// held, and an agent then reads and writes only inside the app's folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentsSettings {
    /// Whether an agent opens any file the user can read: a project, a sound file, a layout to import. Off, it reads
    /// only inside the app's folders. An agent on another PC asks before each file outside them, also while this is on.
    pub read_anywhere: bool,
    /// Whether an agent writes any file the user can write: a project saved as, a layout exported. Off, it writes
    /// only inside the app's folders, which no link and no `..` leave.
    pub write_anywhere: bool,
    /// What an agent asks the person about before it does it with data a project keeps, as a list: `"remove"` before it
    /// removes or replaces something a person put in, `"take_out"` before it writes to disk, `"read_file"` before it reads
    /// a file. The default is none.
    pub data_asks: DataAsks,
}

impl Default for AgentsSettings {
    fn default() -> Self {
        Self {
            read_anywhere: true,
            write_anywhere: false,
            data_asks: DataAsks::NONE,
        }
    }
}

impl AgentsSettings {
    /// The reach of a section that is held: inside the app's folders, for reads and writes, and every act on data asks.
    pub const HELD: Self = Self {
        read_anywhere: false,
        write_anywhere: false,
        data_asks: DataAsks::ALL,
    };
}

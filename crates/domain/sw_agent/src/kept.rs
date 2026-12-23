//! What a project keeps of an agent's tile, and what only this PC keeps.
//!
//! A project may come from someone else: it names a preset and never a command line, a folder or a program, so opening
//! one starts nothing and shows nothing of another PC. Neither keeps the text, the environment or the token.

use crate::{Preset, TileId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// Most tiles this PC keeps the start of; the oldest used goes first.
pub const HERE_MAX: usize = 256;

/// A tile as its project keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptTile {
    /// The tile; `None` until it is first shown, and on the web.
    pub tile: Option<TileId>,
    /// What it runs; `None` for a tile that still offers the presets.
    pub preset: Option<Preset>,
    /// Its name: "Claude 2".
    #[serde(default)]
    pub name: String,
}

/// How a tile was last started, on this PC alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptHere {
    /// The id of the agent's conversation, for Resume.
    pub conversation: Option<String>,
    /// The folder it runs in.
    pub folder: Option<PathBuf>,
    /// The command line the person typed, for [Preset::Other].
    pub typed: Option<String>,
    /// When it was last started, seconds since 1970: past [HERE_MAX] the oldest goes.
    #[serde(default)]
    pub used: u64,
}

/// Why this PC's file of the tiles was not read or written.
#[derive(Debug)]
pub enum KeptError {
    /// The file.
    File(io::Error),
    /// Its text is not this file's.
    Format(serde_json::Error),
}

impl core::fmt::Display for KeptError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(error) => write!(f, "how the agents were started is not kept: {error}"),
            Self::Format(error) => write!(f, "the file of the agents' starts is not readable: {error}"),
        }
    }
}

impl core::error::Error for KeptError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Format(error) => Some(error),
        }
    }
}

/// What this PC keeps of the agents' tiles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    /// Where each program lies, when the person named the file.
    #[serde(default)]
    pub programs: BTreeMap<String, PathBuf>,
    /// The folder last used, for a tile of a project without a file.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    /// Each tile's last start.
    #[serde(default)]
    pub tiles: BTreeMap<TileId, KeptHere>,
}

impl Here {
    /// Reads `file`; empty when there is none.
    ///
    /// # Errors
    ///
    /// [KeptError] when it is not readable: the caller goes on with an empty one and says so.
    pub fn read(file: &Path) -> Result<Self, KeptError> {
        match std::fs::read(file) {
            Ok(text) => serde_json::from_slice(&text).map_err(KeptError::Format),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(KeptError::File(error)),
        }
    }

    /// Writes `file`, which only this user may read.
    ///
    /// # Errors
    ///
    /// [KeptError] when it is not written.
    pub fn write(&self, file: &Path) -> Result<(), KeptError> {
        // TODO(AI-25): written beside and renamed, mode 0600, at most HERE_MAX tiles.
        let text = serde_json::to_vec_pretty(self).map_err(KeptError::Format)?;
        std::fs::write(file, text).map_err(KeptError::File)
    }
}

#[cfg(test)]
mod tests {
    use super::{Here, KeptHere, KeptTile};
    use crate::{Preset, TileId};

    #[test]
    fn a_project_keeps_no_command_line_and_this_pc_reads_its_file_back() {
        let tile = KeptTile {
            tile: Some(TileId(7)),
            preset: Some(Preset::Other),
            name: "Command 1".to_owned(),
        };
        let text = serde_json::to_string(&tile).expect("writes");
        assert_eq!(text, r#"{"tile":7,"preset":"other","name":"Command 1"}"#);
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("agents.json");
        assert_eq!(Here::read(&file).expect("none yet"), Here::default());
        let typed = KeptHere { typed: Some("aider --x".to_owned()), ..KeptHere::default() };
        let here = Here { tiles: [(TileId(7), typed)].into(), ..Here::default() };
        here.write(&file).expect("writes");
        assert_eq!(Here::read(&file).expect("reads"), here);
    }
}

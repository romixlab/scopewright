//! How much RAM the live values of the open panels take (REC-25).

use crate::Bytes;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The live values of the open panels, which no project keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiveSettings {
    /// Most bytes of RAM they take in each open project, at least 1 MiB; past them the oldest go. RAM is taken only as
    /// values come. The default, 32 MiB, holds at least 2 min of 64 values read 20 times a second, 3.5 min of 20 dongles.
    #[schemars(with = "u64")]
    pub memory: Bytes,
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self { memory: Bytes::new(32 << 20) }
    }
}

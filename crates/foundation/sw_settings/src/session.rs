//! The settings of a session's tapes (PLAT-8).

use exact_units::Count;
use exact_units::units::Byte;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The size of a file opened into a session.
pub type FileSize = Count<Byte, u64>;

/// How a session groups its runs into tapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSettings {
    /// A file opened into the session at least this large, in bytes, joins tape 1 and shows a bar offering it a tape
    /// of its own; below it, nothing is asked. The default is 4 GiB.
    #[schemars(with = "u64")]
    pub new_tape_offer_bytes: FileSize,
}

impl Default for SessionSettings {
    fn default() -> Self {
        const NEW_TAPE_OFFER: FileSize = FileSize::new(4 * 1024 * 1024 * 1024);
        Self { new_tape_offer_bytes: NEW_TAPE_OFFER }
    }
}

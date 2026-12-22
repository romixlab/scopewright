//! What the start page shows while the session has no track (PLAT-56).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What the start page shows while the session has no track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StartSettings {
    /// Whether the start page plays the demo loop above its actions until the first click or key press.
    pub demo_loop: bool,
}

impl Default for StartSettings {
    fn default() -> Self {
        Self { demo_loop: true }
    }
}

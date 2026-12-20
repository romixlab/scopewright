//! How the panels' calls run on the session runtime, are tried again and are logged when slow (PLAT-53).

use core::num::NonZeroU8;
use exact_units::Millis;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the panels' calls run: every call and followed stream is a promise on the session runtime, never on the GUI
/// thread. Read at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallsSettings {
    /// Calls in flight at most; one more fails at once and its panel says so.
    pub calls_max: u16,
    /// Streams followed at most, such as a port's receive stream or a watched value.
    pub follows_max: u16,
    /// Items of one followed stream kept until a frame takes them; more are dropped and counted as skipped.
    pub follow_queue_max: u32,
    /// Milliseconds after which a call still running is logged as slow.
    #[schemars(with = "u32")]
    pub slow_after: Millis<u32>,
    /// Milliseconds one poll of a call may take in a debug build before it is logged as blocking.
    #[schemars(with = "u32")]
    pub poll_slow: Millis<u32>,
    /// Tries of a read in all, the first one included; only a transient failure, such as a busy session, is tried
    /// again.
    pub tries_max: NonZeroU8,
    /// Milliseconds a read waits after its first failure; each later wait doubles, up to `calls.retry_wait_max`.
    #[schemars(with = "u32")]
    pub retry_wait: Millis<u32>,
    /// Milliseconds a read waits at most between tries.
    #[schemars(with = "u32")]
    pub retry_wait_max: Millis<u32>,
    /// A frame that takes longer is logged as slow, with the calls in flight: `"off"` or `{ millis = N }`. The
    /// default is 50 ms.
    pub slow_frame: SlowFrame,
}

impl Default for CallsSettings {
    fn default() -> Self {
        Self {
            calls_max: 64,
            follows_max: 32,
            follow_queue_max: 1024,
            slow_after: Millis::new(1_000),
            poll_slow: Millis::new(20),
            tries_max: NonZeroU8::new(4).expect("4 is not zero"),
            retry_wait: Millis::new(250),
            retry_wait_max: Millis::new(5_000),
            slow_frame: SlowFrame::Millis(Millis::new(50)),
        }
    }
}

/// When a frame is logged as slow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SlowFrame {
    /// Never.
    Off,
    /// Once it takes longer than this many milliseconds.
    Millis(#[schemars(with = "u32")] Millis<u32>),
}

impl SlowFrame {
    /// The time past which a frame is slow; `None` when off.
    pub fn millis(self) -> Option<Millis<u32>> {
        match self {
            Self::Off => None,
            Self::Millis(millis) => Some(millis),
        }
    }
}

//! How much a film may take while it is made.

use ww_si::units::Frame;
use ww_si::{Bytes, Count, Millis};

/// A film ends and is kept once the disk has no more than this left: its index still fits.
pub const FREE_MIN: Bytes<u64> = Bytes::new(1 << 30);

/// Most frames that wait for the encoder; the next one is left out and counted.
pub const FRAMES_QUEUED_MAX: Count<Frame, u8> = Count::new(4);

/// Longest voice that waits for the encoder; what comes past it is silence.
pub const VOICE_QUEUED_MAX: Millis<u32> = Millis::new(2_000);

//! How much a film may take while it is made, and how many are remembered.

use ww_si::units::Frame;
use ww_si::{Bytes, Count, Millis, Secs};

/// A film ends and is kept once the disk has no more than this left: its index still fits.
pub const FREE_MIN: Bytes<u64> = Bytes::new(1 << 30);

/// Most frames that wait for the encoder; the next one is left out and counted.
pub const FRAMES_QUEUED_MAX: Count<Frame, u8> = Count::new(4);

/// Longest voice that waits for the encoder; what comes past it is silence.
pub const VOICE_QUEUED_MAX: Millis<u32> = Millis::new(2_000);

/// Most films of agents remembered after they left the list; past it a file stays on the disk.
pub(crate) const UNWANTED_MAX: usize = 1_024;

/// Most films that a crash cut off and one start finishes; the next start takes the rest.
pub(crate) const RECOVERED_MAX: usize = 64;

/// How long nobody wrote to the file of a film that a crash cut off, on a disk that knows whether an app holds it: another app
/// makes the file a moment before it holds it, and lets go of it a moment before it gives it its name.
pub(crate) const HELD_AGE_MIN: Secs<u64> = Secs::new(3);
/// The same on a disk without locks.
pub(crate) const RECOVER_AGE_MIN: Secs<u64> = Secs::new(60);

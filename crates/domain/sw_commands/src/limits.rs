//! How much a session keeps in RAM and when it moves to disk, and the stores made within it (PLAT-8): see [crate::memory].

use sw_adc::tracks::carrying_channels;
use sw_capture::{CaptureError, Captures};
use sw_session_clock::SessionClock;
use sw_settings::{Bytes, MemoryFull, SessionSettings};
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::Second;
use ww_si::{Nanos, Secs};

/// When a session's data in RAM moves to disk, how much RAM it holds, and how long a spilled untitled project stays
/// to be recovered: the settings `session.*` on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of data in RAM past which a session spills to disk; `None` spills never by its size.
    pub spill_bytes: Option<Bytes>,
    /// How long data stays unsaved in RAM before the session spills to disk; `None` spills never by that time.
    pub spill_idle: Option<Nanos<i64>>,
    /// Most bytes a session's store holds in RAM.
    pub memory_max: Bytes,
    /// What a new session's store does at `memory_max`.
    pub memory_full: MemoryFull,
    /// How long before `memory_max` is expected a session tells it; 0 never.
    pub memory_warn: Secs<u32>,
    /// Most bytes scripts and agents add to a session, their analyses included (SCR-1).
    pub added_max: Bytes,
    /// How long a spilled untitled project stays in the untitled folder before it is removed unopened (PLAT-20).
    pub untitled_keep: Secs<u64>,
}

impl Limits {
    /// The limits `settings` set on a machine of `machine` bytes of RAM, `None` when not known.
    pub fn of(settings: &SessionSettings, machine: Option<Bytes>) -> Self {
        let idle = settings
            .spill_idle
            .secs()
            .map(|secs| Nanos::new(i64::from(secs.get()).saturating_mul(1_000_000_000)));
        let keep = settings
            .untitled_keep
            .convert::<Second, One, u64>()
            .expect("every day count is a whole number of seconds");
        Self {
            spill_bytes: settings.spill_bytes.bytes(),
            spill_idle: idle,
            memory_max: settings.memory_max.bytes(machine),
            memory_full: settings.memory_full,
            memory_warn: settings.memory_warn,
            added_max: settings.added_max,
            untitled_keep: keep,
        }
    }
}

impl Default for Limits {
    /// The default settings on a machine of unknown RAM.
    fn default() -> Self {
        Self::of(&SessionSettings::default(), None)
    }
}

/// `captures`, each run they begin carrying the APIs of the items the app writes beside its own: the channels of a
/// converter and the frames of a bus, which a recording and a script's track (SCR-13) hold.
pub(crate) fn carrying(captures: Captures) -> Captures {
    sw_can::carrying_frames(carrying_channels(captures))
}

/// A store in memory for a new session with `record` on `clock`, of at most `limits.memory_max`, that stops or drops
/// there as `limits.memory_full` says. Its runs carry the API of a converter's channels (ADC-1).
///
/// # Errors
///
/// [CaptureError] when the store cannot be made, such as a `memory_max` below eventfull's least.
pub(crate) fn store(limits: &Limits, record: [u8; 16], clock: SessionClock) -> Result<Captures, CaptureError> {
    let drops = limits.memory_full == MemoryFull::DropOldest;
    Captures::kept(limits.memory_max, drops, app_session(record), clock).map(carrying)
}

/// The session of the app's calls in each store a session with `record` writes: the record's first bytes.
pub(crate) fn app_session(record: [u8; 16]) -> u64 {
    let mut first = [0; 8];
    first.copy_from_slice(&record[..8]);
    u64::from_le_bytes(first)
}

/// Whether the store `captures` moved to a project file.
pub(crate) fn on_disk(captures: &Captures) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return captures.spilled_to().is_some();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = captures;
        false
    }
}

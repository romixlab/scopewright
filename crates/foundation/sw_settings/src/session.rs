//! The settings of a session: how it groups its runs into tapes, how much data it keeps in RAM and what happens at
//! that limit, when it moves to disk, and how many may be open at once (PLAT-8).

use core::num::NonZeroUsize;
use exact_units::units::Byte;
use exact_units::{Count, Days, Millis, Percent, Secs};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A size of a session's data or of a file opened into it, in bytes.
pub type Bytes = Count<Byte, u64>;

/// What [MemoryMax::Share] takes a share of when the machine's RAM is not known: 4 GiB, all a wasm32 build reaches.
pub const MACHINE_BYTES_UNKNOWN: Bytes = Bytes::new(4 << 30);

/// How a session groups its runs into tapes, when a session in RAM moves to disk, how much RAM it may hold, how
/// many sessions may be open at once, and how long a spilled untitled project stays to be recovered.
///
/// A new session keeps its data in RAM up to [Self::memory_max]; there [Self::memory_full] stops its recording or
/// drops its oldest data. A forecast warns [Self::memory_warn] before that. Where it has a disk, it spills to the
/// untitled folder past [Self::spill_bytes] or once data sat unsaved for [Self::spill_idle], both off by default:
/// `session.project.spill` and Save move it. A spilled untitled project left past [Self::untitled_keep], or one without
/// tapes and user items, is removed at the next start (PLAT-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSettings {
    /// A file opened into the session at least this large, in bytes, joins tape 1 and shows a bar offering it a tape
    /// of its own; below it, nothing is asked. The default is 4 GiB.
    #[schemars(with = "u64")]
    pub new_tape_offer_bytes: Bytes,
    /// A file opened into a session in RAM whose samples take at least this many bytes asks first whether the session
    /// spills to disk before the file is read, so RAM holds only the pieces in flight. The default is 256 MiB.
    #[schemars(with = "u64")]
    pub import_spill_bytes: Bytes,
    /// Bytes of data past which a session in RAM spills to the untitled folder on disk: `"off"` (the default) or
    /// `{ bytes = N }`.
    pub spill_bytes: SpillBytes,
    /// How long data stays unsaved in RAM before the session spills to the untitled folder on disk: `"off"` (the
    /// default) or `{ secs = N }`.
    pub spill_idle: SpillIdle,
    /// Most RAM a session's data holds: a share of the machine's RAM, or bytes. What happens there is
    /// `session.memory_full`.
    pub memory_max: MemoryMax,
    /// What a session in RAM does at `session.memory_max`: `"stop"` its recording, nothing dropped (the default), or
    /// `"drop_oldest"`, the recording going on and its oldest data leaving RAM.
    pub memory_full: MemoryFull,
    /// Seconds before `session.memory_max` is expected at the current fill rate that a notice warns; 0 never warns.
    #[schemars(with = "u32")]
    pub memory_warn: Secs<u32>,
    /// Most bytes agents, scripts and their analyses add to one session, together (SCR-1). A session that drops its
    /// oldest data at `session.memory_max` takes at most a quarter of that instead. The default is 4 GiB.
    #[schemars(with = "u64")]
    pub added_max: Bytes,
    /// Most sessions open at once, one per open project; past it `session.new` and `open` are refused. The contract
    /// keeps a hard upper bound of its own for its lists, so a value past it counts as that bound instead.
    pub open_max: NonZeroUsize,
    /// Days a spilled untitled project stays in the untitled folder, offered back at the next start, before it is
    /// removed unopened. The setting is `session.untitled_keep_days`.
    #[schemars(with = "u16")]
    #[serde(rename = "untitled_keep_days")]
    pub untitled_keep: Days<u16>,
    /// Seconds of a gap where no track has data from which the timeline of a dated session folds it into a band
    /// (FILE-13, TL-50); a session of undated runs shows true time. The default is 600, 10 min.
    #[schemars(with = "u32")]
    pub fold_from: Secs<u32>,
    /// Worker threads of the session runtime, which serve the window's calls so none runs on the GUI thread; disk
    /// work runs on a pool beside them. Read at start. The default is 2 (PLAT-53).
    pub threads: NonZeroUsize,
    /// Milliseconds between two readings of a converter's channel while it records (ADC-1); 0 counts as 1. A
    /// recording takes it as it starts. The setting is `session.adc_read_every_ms`; the default is 100, 10 readings a
    /// second.
    #[schemars(with = "u32")]
    #[serde(rename = "adc_read_every_ms")]
    pub adc_read_every: Millis<u32>,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            new_tape_offer_bytes: Bytes::new(4 << 30),
            import_spill_bytes: Bytes::new(256 << 20),
            spill_bytes: SpillBytes::Off,
            spill_idle: SpillIdle::Off,
            memory_max: MemoryMax::default(),
            memory_full: MemoryFull::Stop,
            memory_warn: Secs::new(300),
            added_max: Bytes::new(4 << 30),
            open_max: NonZeroUsize::new(16).expect("not zero"),
            untitled_keep: Days::new(14),
            fold_from: Secs::new(600),
            threads: NonZeroUsize::new(2).expect("not zero"),
            adc_read_every: Millis::new(100),
        }
    }
}

/// When a session in RAM spills to disk by its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpillBytes {
    /// Never by its size.
    #[default]
    Off,
    /// Past this many bytes in RAM.
    Bytes(#[schemars(with = "u64")] Bytes),
}

impl SpillBytes {
    /// The bytes past which it spills; `None` when off.
    pub fn bytes(self) -> Option<Bytes> {
        match self {
            Self::Off => None,
            Self::Bytes(bytes) => Some(bytes),
        }
    }
}

/// When a session in RAM spills to disk by the time its data sat unsaved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpillIdle {
    /// Never by that time.
    #[default]
    Off,
    /// Once data sat unsaved this many seconds.
    Secs(#[schemars(with = "u32")] Secs<u32>),
}

impl SpillIdle {
    /// The time after which it spills; `None` when off.
    pub fn secs(self) -> Option<Secs<u32>> {
        match self {
            Self::Off => None,
            Self::Secs(secs) => Some(secs),
        }
    }
}

/// What a session in RAM does once it holds `session.memory_max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemoryFull {
    /// Its recording stops; nothing is dropped.
    #[default]
    Stop,
    /// The recording goes on; its oldest data leaves RAM, counted and shown as holes.
    DropOldest,
}

/// The most RAM a session's data holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemoryMax {
    /// A share of the machine's RAM, in percent.
    Share(#[schemars(with = "u8")] Percent<u8>),
    /// A number of bytes.
    Bytes(#[schemars(with = "u64")] Bytes),
}

impl Default for MemoryMax {
    fn default() -> Self {
        Self::Share(Percent::new(80))
    }
}

impl MemoryMax {
    /// The bytes it stands for on a machine with `machine` bytes of RAM; [MACHINE_BYTES_UNKNOWN] when not known.
    pub fn bytes(self, machine: Option<Bytes>) -> Bytes {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Share(share) => {
                let machine = machine.unwrap_or(MACHINE_BYTES_UNKNOWN).get();
                let share = u64::from(share.get().min(100));
                Bytes::new(machine / 100 * share + machine % 100 * share / 100)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bytes, MACHINE_BYTES_UNKNOWN, MemoryFull, MemoryMax, SessionSettings, SpillBytes, SpillIdle};
    use exact_units::Percent;

    #[test]
    fn a_share_is_of_the_machines_ram_or_of_the_unknown_size() {
        let machine = Bytes::new(32 << 30);
        let share = MemoryMax::default();
        assert_eq!(share.bytes(Some(machine)), Bytes::new((32 << 30) / 100 * 80 + (32 << 30) % 100 * 80 / 100));
        assert_eq!(MemoryMax::Share(Percent::new(100)).bytes(Some(machine)), machine);
        assert_eq!(MemoryMax::Share(Percent::new(250)).bytes(None), MACHINE_BYTES_UNKNOWN, "past 100 % is all of it");
        assert_eq!(MemoryMax::Bytes(Bytes::new(1 << 20)).bytes(Some(machine)), Bytes::new(1 << 20));
    }

    #[test]
    fn automatic_spill_is_off_and_a_full_session_stops_by_default() {
        let settings = SessionSettings::default();
        assert_eq!((settings.spill_bytes, settings.spill_idle), (SpillBytes::Off, SpillIdle::Off));
        assert_eq!((settings.spill_bytes.bytes(), settings.spill_idle.secs()), (None, None));
        assert_eq!(settings.memory_full, MemoryFull::Stop);
        assert_eq!(settings.memory_warn.get(), 300, "a notice 5 minutes before the RAM limit");
    }

    #[test]
    fn at_most_16_sessions_open_by_default() {
        assert_eq!(SessionSettings::default().open_max.get(), 16);
    }

    #[test]
    fn an_untitled_project_is_kept_14_days_by_default() {
        assert_eq!(SessionSettings::default().untitled_keep.get(), 14);
    }
}

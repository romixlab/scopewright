//! The settings of a session: how it groups its runs into tapes, how much data it keeps in RAM, when that moves to
//! disk, and how many may be open at once (PLAT-8).

use core::num::NonZeroUsize;
use exact_units::units::Byte;
use exact_units::{Count, Days, Percent, Secs};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A size of a session's data or of a file opened into it, in bytes.
pub type Bytes = Count<Byte, u64>;

/// What [MemoryMax::Share] takes a share of when the machine's RAM is not known: 4 GiB, all a wasm32 build reaches.
pub const MACHINE_BYTES_UNKNOWN: Bytes = Bytes::new(4 << 30);

/// How a session groups its runs into tapes, when a session in RAM moves to disk, how much RAM it may hold, how
/// many sessions may be open at once, and how long a spilled untitled project stays to be recovered.
///
/// A new session keeps its data in RAM and never drops any of it. Where it has a disk, it spills to the untitled
/// folder past [Self::spill_bytes] or once data sat unsaved for [Self::spill_idle]. Without a disk (the web build, a
/// spill that failed) only [Self::memory_max] bounds it: there a recording stops. A spilled untitled project left
/// past [Self::untitled_keep], or one without tapes and user items, is removed at the next start (PLAT-20).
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
    /// Bytes of data past which a session in RAM spills to the untitled folder on disk.
    #[schemars(with = "u64")]
    pub spill_bytes: Bytes,
    /// Seconds data stays unsaved in RAM before the session spills to the untitled folder on disk.
    #[schemars(with = "u32")]
    pub spill_idle: Secs<u32>,
    /// Most RAM a session's data holds: a share of the machine's RAM, or bytes. Past it a recording stops; data is
    /// never dropped.
    pub memory_max: MemoryMax,
    /// Most sessions open at once, one per open project; past it `session.new` and `open` are refused. The contract
    /// keeps a hard upper bound of its own for its lists, so a value past it counts as that bound instead.
    pub open_max: NonZeroUsize,
    /// Days a spilled untitled project stays in the untitled folder, offered back at the next start, before it is
    /// removed unopened. The setting is `session.untitled_keep_days`.
    #[schemars(with = "u16")]
    #[serde(rename = "untitled_keep_days")]
    pub untitled_keep: Days<u16>,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            new_tape_offer_bytes: Bytes::new(4 << 30),
            import_spill_bytes: Bytes::new(256 << 20),
            spill_bytes: Bytes::new(512 << 20),
            spill_idle: Secs::new(300),
            memory_max: MemoryMax::default(),
            open_max: NonZeroUsize::new(16).expect("not zero"),
            untitled_keep: Days::new(14),
        }
    }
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
    use super::{Bytes, MACHINE_BYTES_UNKNOWN, MemoryMax, SessionSettings};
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
    fn at_most_16_sessions_open_by_default() {
        assert_eq!(SessionSettings::default().open_max.get(), 16);
    }

    #[test]
    fn an_untitled_project_is_kept_14_days_by_default() {
        assert_eq!(SessionSettings::default().untitled_keep.get(), 14);
    }
}

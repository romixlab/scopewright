//! What a sound card records at first, and when the Record panel calls the level of an input fine (REC-2, REC-3,
//! REC-14).

use crate::Db;
use exact_units::prefix::One;
use exact_units::units::Hertz;
use exact_units::{Fixed, Millis, Secs};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Samples a second.
pub type RecordRate = Fixed<Hertz, One, u32>;

/// What a sound card records at first, and how the Record panel judges and shows a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordSettings {
    /// The rate a sound card records at until the person chooses another for it, as "48 kHz". A card without it takes
    /// the nearest rate above, else the nearest below.
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub default_rate: RecordRate,
    /// Where a fine level starts, below full scale, as "-24 dB": a highest peak under it is quiet.
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub level_from: Db,
    /// Where a fine level ends, below full scale, as "-6 dB": a highest peak over it is nearly too loud.
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub level_to: Db,
    /// How far back the highest peak that judges a level is looked for, as "30 s".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub level_window: Secs<u32>,
    /// How long the number beside a level holds its peak, as "3 s".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub level_hold: Millis<u32>,
}

impl RecordSettings {
    /// Where a fine level starts and ends, the lower one first, whichever way round they are set.
    pub fn level_zone(&self) -> (Db, Db) {
        (self.level_from.min(self.level_to), self.level_from.max(self.level_to))
    }
}

impl Default for RecordSettings {
    fn default() -> Self {
        Self {
            default_rate: RecordRate::new(48_000),
            level_from: Db::new(-240),
            level_to: Db::new(-60),
            level_window: Secs::new(30),
            level_hold: Millis::new(3_000),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Db, RecordRate, tool};
    use vc_settings::Layer;

    #[test]
    fn a_file_sets_the_rate_and_the_zone_with_their_units() {
        let file = "[record]\ndefault_rate = \"96 kHz\"\nlevel_from = \"-3 dB\"\nlevel_to = \"-20.5 dB\"\nlevel_hold = \"500 ms\"\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let record = loaded.settings.record;
        assert_eq!(record.default_rate, RecordRate::new(96_000));
        assert_eq!(record.level_zone(), (Db::new(-205), Db::new(-30)), "the lower end comes first");
        assert_eq!((record.level_hold.get(), record.level_window.get()), (500, 30));
    }
}

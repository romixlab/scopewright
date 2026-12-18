//! What a save keeps of the derived tracks the analyses compute: per kind, their data or their recipe alone (TL-230).

use crate::session::Bytes;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a save keeps of each analysis' results. A project always keeps a result's recipe; its data only as its kind's
/// `save` says. A result whose data the project lacks is computed again when the project opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisSettings {
    /// The spectrograms of sound tracks (TL-10): fast to compute again, large to keep.
    pub spectrogram: AnalysisKind,
    /// The bursts of series tracks (TL-15).
    pub bursts: AnalysisKind,
    /// The rates of events tracks (TL-17).
    pub rate: AnalysisKind,
}

impl Default for AnalysisSettings {
    fn default() -> Self {
        Self {
            spectrogram: AnalysisKind { save: SaveData::Never },
            bursts: AnalysisKind { save: SaveData::Always },
            rate: AnalysisKind { save: SaveData::Always },
        }
    }
}

/// The settings of one kind of analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisKind {
    /// Whether a save keeps a result's data: always, never, or under a size in bytes. A result not kept is held in
    /// RAM, marked unsaved, and computed again when the project opens.
    pub save: SaveData,
}

/// Whether a save keeps a derived track's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveData {
    /// Always: the result is written into the project as it is computed.
    Always,
    /// Never: the result stays in RAM; the project keeps its recipe.
    Never,
    /// When the result holds at most this many bytes at the save, a save of a project on disk keeps it.
    Under(#[schemars(with = "u64")] Bytes),
}

impl SaveData {
    /// Whether a save keeps a result that holds `bytes`.
    pub fn keeps(self, bytes: Bytes) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Under(max) => bytes <= max,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AnalysisSettings, SaveData};
    use crate::Bytes;

    #[test]
    fn a_spectrogram_is_computed_again_and_the_others_are_saved_by_default() {
        let settings = AnalysisSettings::default();
        assert_eq!(settings.spectrogram.save, SaveData::Never);
        assert_eq!((settings.bursts.save, settings.rate.save), (SaveData::Always, SaveData::Always));
    }

    #[test]
    fn under_a_size_keeps_a_result_up_to_that_size() {
        let under = SaveData::Under(Bytes::new(100));
        assert!(under.keeps(Bytes::new(100)), "up to the size");
        assert!(!under.keeps(Bytes::new(101)), "not past it");
        assert!(SaveData::Always.keeps(Bytes::new(u64::MAX)), "always");
        assert!(!SaveData::Never.keeps(Bytes::new(0)), "never");
    }
}

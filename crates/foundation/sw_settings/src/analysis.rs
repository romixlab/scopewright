//! What a save keeps of the derived tracks the analyses compute: per kind, their data or their recipe alone (TL-230),
//! and whether a run placed on an analysed lane later is computed at once (TL-244). And on how many threads all of them
//! compute (PLAT-88).

use crate::session::Bytes;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::num::NonZeroUsize;

/// What a save keeps of each analysis' results. A project always keeps a result's recipe; its data only as its kind's
/// `save` says. A result whose data the project lacks is computed again when the project opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisSettings {
    /// Threads that compute at once, shared by the analyses, filters, charts and decoders in turns (PLAT-88): all the
    /// machine has, or a count. They run at low priority, except on Windows. A change takes effect at once.
    pub threads: ComputeThreads,
    /// The spectrograms of sound tracks (TL-10): fast to compute again, large to keep.
    pub spectrogram: AnalysisKind,
    /// The bursts of series tracks (TL-15).
    pub bursts: AnalysisKind,
    /// The rates of events tracks (TL-17).
    pub rate: AnalysisKind,
    /// The filter tracks of events tracks (TL-263): a copy of the events that pass.
    pub filter: AnalysisKind,
    /// The heat maps of events tracks (TL-264): events per bin of a field and per window.
    pub heat_map: AnalysisKind,
    /// The packet lanes of frames tracks (NET-7): a copy of the packets that pass a display filter.
    pub packets: AnalysisKind,
    /// The decays and the groups of bursts (TL-388): every burst of a bursts track again, with what was measured.
    pub burst_groups: AnalysisKind,
    /// The operators on series tracks (TL-283), such as a track's channels split into tracks of their own.
    pub operator: AnalysisKind,
    /// The results of the analysis scripts (SCR-4).
    pub script: AnalysisKind,
}

impl Default for AnalysisSettings {
    fn default() -> Self {
        Self {
            threads: ComputeThreads::All,
            spectrogram: AnalysisKind { save: SaveData::Never, added: AddedRun::Compute },
            bursts: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            rate: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            filter: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            heat_map: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            packets: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            burst_groups: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            operator: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
            script: AnalysisKind { save: SaveData::Always, added: AddedRun::Compute },
        }
    }
}

/// How many threads compute at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ComputeThreads {
    /// As many as the machine runs at once.
    All,
    /// This many, at least one.
    Count(NonZeroUsize),
}

impl ComputeThreads {
    /// The count chosen; `None` for all the machine has.
    pub fn chosen(self) -> Option<NonZeroUsize> {
        match self {
            Self::All => None,
            Self::Count(count) => Some(count),
        }
    }
}

/// The settings of one kind of analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AnalysisKind {
    /// Whether a save keeps a result's data: always, never, or under a size in bytes. A result not kept is held in
    /// RAM, marked unsaved, and computed again when the project opens.
    pub save: SaveData,
    /// Whether a run placed on an analysed lane later, such as a file dropped onto its track, gets its part of the
    /// result at once, or waits until the lane's analysis is asked for again.
    pub added: AddedRun,
}

/// What an analysis does with a run placed on its lane later (TL-244).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AddedRun {
    /// Its part is computed at once, as a job of its own.
    Compute,
    /// It waits without a part; the lane's Compute entry computes what waits.
    Wait,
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
    use super::{AddedRun, AnalysisSettings, ComputeThreads, SaveData};
    use crate::{Bytes, tool};
    use vc_settings::Layer;

    #[test]
    fn a_spectrogram_is_computed_again_and_the_others_are_saved_by_default() {
        let settings = AnalysisSettings::default();
        assert_eq!(settings.spectrogram.save, SaveData::Never);
        let saved = [
            settings.bursts.save,
            settings.rate.save,
            settings.filter.save,
            settings.heat_map.save,
            settings.packets.save,
            settings.burst_groups.save,
            settings.operator.save,
            settings.script.save,
        ];
        assert!(saved.iter().all(|save| *save == SaveData::Always), "{saved:?}");
    }

    #[test]
    fn a_run_added_to_an_analysed_lane_is_computed_at_once_by_default() {
        let settings = AnalysisSettings::default();
        let kinds = [
            settings.spectrogram,
            settings.bursts,
            settings.rate,
            settings.filter,
            settings.heat_map,
            settings.packets,
            settings.burst_groups,
            settings.operator,
            settings.script,
        ];
        assert!(kinds.iter().all(|kind| kind.added == AddedRun::Compute), "{kinds:?}");
    }

    #[test]
    fn all_threads_compute_unless_a_file_says_how_many() {
        let threads = |text: &str| {
            let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", text).resolve();
            loaded.settings.analysis.threads
        };
        assert_eq!(threads(""), ComputeThreads::All, "the default");
        assert_eq!(threads("[analysis]\nthreads = \"all\"\n"), ComputeThreads::All);
        let three = threads("[analysis]\nthreads = { count = 3 }\n");
        assert_eq!(three.chosen().map(|count| count.get()), Some(3));
        assert_eq!(
            threads("[analysis]\nthreads = { count = 0 }\n"),
            ComputeThreads::All,
            "no thread would compute nothing"
        );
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

//! How the timeline draws its lanes where a lane sets nothing of its own (TL-304).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the timeline draws its lanes where a lane sets nothing of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct TimelineSettings {
    /// Which levels a spectrogram's colours cover: `"all"` of them (the default, nothing is hidden), from the average
    /// of its `"quietest"` area up, or `"60 dB"`, `"80 dB"`, `"90 dB"` or `"120 dB"` below its top. A lane's menu sets
    /// another for that lane.
    pub spectrogram_levels: SpectrogramLevels,
}

/// Which levels a spectrogram's colours cover; what is fainter takes the lowest colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpectrogramLevels {
    /// Every level it holds.
    #[default]
    All,
    /// From the average level of its quietest area up.
    Quietest,
    /// At most 60 dB below its top.
    #[serde(rename = "60 dB")]
    Db60,
    /// At most 80 dB below its top.
    #[serde(rename = "80 dB")]
    Db80,
    /// At most 90 dB below its top.
    #[serde(rename = "90 dB")]
    Db90,
    /// At most 120 dB below its top.
    #[serde(rename = "120 dB")]
    Db120,
}

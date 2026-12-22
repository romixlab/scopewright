//! How the timeline draws its lanes where a lane sets nothing of its own (TL-304), and how its lanes fold (TL-318).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the timeline draws its lanes where a lane sets nothing of its own, and how its lanes fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TimelineSettings {
    /// Which levels a spectrogram's colours cover: `"all"` of them (the default, nothing is hidden), from the average
    /// of its `"quietest"` area up, or `"60 dB"`, `"80 dB"`, `"90 dB"` or `"120 dB"` below its top. A lane's menu sets
    /// another for that lane.
    pub spectrogram_levels: SpectrogramLevels,
    /// Whether a lane folds to one line by the arrow in its head. Off, every lane stands open. The timeline's own
    /// settings set another for a project.
    pub fold_lanes: bool,
    /// How high a folded lane is, in points, from 16 to 32. The timeline's own settings set another for a project.
    pub folded_height: FoldedHeight,
}

impl Default for TimelineSettings {
    fn default() -> Self {
        Self {
            spectrogram_levels: SpectrogramLevels::default(),
            fold_lanes: true,
            folded_height: FoldedHeight::default(),
        }
    }
}

/// How high a folded lane is, in points: [FoldedHeight::MIN] to [FoldedHeight::MAX].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u8", into = "u8")]
pub struct FoldedHeight(u8);

impl FoldedHeight {
    /// The least, in points: a line of text fits.
    pub const MIN: u8 = 16;
    /// The most, in points.
    pub const MAX: u8 = 32;

    /// The height in points.
    pub const fn points(self) -> u8 {
        self.0
    }
}

impl Default for FoldedHeight {
    fn default() -> Self {
        Self(22)
    }
}

impl From<FoldedHeight> for u8 {
    fn from(height: FoldedHeight) -> Self {
        height.0
    }
}

impl TryFrom<u8> for FoldedHeight {
    type Error = String;

    fn try_from(points: u8) -> Result<Self, String> {
        if (Self::MIN..=Self::MAX).contains(&points) {
            Ok(Self(points))
        } else {
            Err(format!("a folded lane is {} to {} points high, not {points}", Self::MIN, Self::MAX))
        }
    }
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

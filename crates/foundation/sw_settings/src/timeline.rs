//! How the timeline draws its lanes where a lane sets nothing of its own (TL-304), how its lanes fold (TL-318), and the
//! light on what the pointer is over (TL-365).

use crate::MarkerKey;
use exact_units::units::Sample;
use exact_units::{Count, Millis};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the timeline draws its lanes where a lane sets nothing of its own, how its lanes fold, and how it lights what
/// the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TimelineSettings {
    /// Which levels a spectrogram's colours cover: from the average of its quietest area up, but at most `"60 dB"`,
    /// `"80 dB"`, `"90 dB"` or `"120 dB"` (the default) below its top, `"quietest"` without that limit, or `"all"` of
    /// them. A lane's menu sets another for that lane.
    pub spectrogram_levels: SpectrogramLevels,
    /// Whether a lane folds to one line by the arrow in its head. Off, every lane stands open. The timeline's own
    /// settings set another for a project.
    pub fold_lanes: bool,
    /// How high a folded lane is, in points, from 16 to 32. The timeline's own settings set another for a project.
    pub folded_height: FoldedHeight,
    /// Whether the lane under the pointer dims all but the item pointed at. Off, every item stays as bright, and the
    /// card tells the same.
    pub spotlight: bool,
    /// How long the spotlight takes to come and go, in milliseconds from 1 to 1000, or off (the default): at once.
    pub spotlight_animation: SpotlightAnimation,
    /// How wide the light is over a dense group of items, in points, from 8 to 200. The card tells the items in it.
    pub torch_width: TorchWidth,
    /// How long the card's numbers stand before they change again while something moves under the pointer, in
    /// milliseconds, from 50 to 1000.
    pub card_update: CardUpdate,
    /// The most samples an XY view draws of a run, from 1000 to 200000000. Of a longer run it draws the first and says so.
    /// Each sample takes 20 to 40 bytes of memory.
    pub xy_samples_max: XySamplesMax,
    /// The key that places a marker: a letter, alone or with Shift or Alt, such as `"M"` (the default) or `"Shift+M"`.
    /// Not A, C, J, K, L, N or P: the timeline has keys on them.
    pub marker_key: MarkerKey,
}

impl Default for TimelineSettings {
    fn default() -> Self {
        Self {
            spectrogram_levels: SpectrogramLevels::default(),
            fold_lanes: true,
            folded_height: FoldedHeight::default(),
            spotlight: true,
            spotlight_animation: SpotlightAnimation::default(),
            torch_width: TorchWidth::default(),
            card_update: CardUpdate::default(),
            xy_samples_max: XySamplesMax::default(),
            marker_key: MarkerKey::default(),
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
        within(points, (Self::MIN, Self::MAX), "a folded lane's height").map(Self)
    }
}

/// `points` where they lie from `min` to `max`; else an error that names `what` they are.
fn within(points: u8, (min, max): (u8, u8), what: &str) -> Result<u8, String> {
    if (min..=max).contains(&points) {
        Ok(points)
    } else {
        Err(format!("{what} is {min} to {max} points, not {points}"))
    }
}

/// How long the spotlight takes to come and go: written `"off"` or a number of milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "OffOrMillis", into = "OffOrMillis")]
#[schemars(with = "OffOrMillis")]
pub struct SpotlightAnimation(Option<Millis<u16>>);

impl SpotlightAnimation {
    /// The longest.
    pub const MAX: Millis<u16> = Millis::new(1000);

    /// The time it takes; `None` when it comes and goes at once.
    pub const fn millis(self) -> Option<Millis<u16>> {
        self.0
    }
}

/// [SpotlightAnimation] as written.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
enum OffOrMillis {
    Off(Off),
    Millis(#[schemars(with = "u16")] Millis<u16>),
}

/// The word for no animation.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Off {
    Off,
}

impl From<SpotlightAnimation> for OffOrMillis {
    fn from(animation: SpotlightAnimation) -> Self {
        animation.0.map_or(Self::Off(Off::Off), Self::Millis)
    }
}

impl TryFrom<OffOrMillis> for SpotlightAnimation {
    type Error = String;

    fn try_from(written: OffOrMillis) -> Result<Self, String> {
        match written {
            OffOrMillis::Off(Off::Off) => Ok(Self(None)),
            OffOrMillis::Millis(time) if (Millis::new(1)..=Self::MAX).contains(&time) => Ok(Self(Some(time))),
            OffOrMillis::Millis(time) => Err(format!("the animation is \"off\" or 1 to {} ms long, not {}", Self::MAX.get(), time.get())),
        }
    }
}

/// How wide the light over a dense group is, in points: [TorchWidth::MIN] to [TorchWidth::MAX].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u8", into = "u8")]
pub struct TorchWidth(u8);

impl TorchWidth {
    /// The least, in points.
    pub const MIN: u8 = 8;
    /// The most, in points.
    pub const MAX: u8 = 200;

    /// The width in points.
    pub const fn points(self) -> u8 {
        self.0
    }
}

impl Default for TorchWidth {
    fn default() -> Self {
        Self(24)
    }
}

impl From<TorchWidth> for u8 {
    fn from(width: TorchWidth) -> Self {
        width.0
    }
}

impl TryFrom<u8> for TorchWidth {
    type Error = String;

    fn try_from(points: u8) -> Result<Self, String> {
        within(points, (Self::MIN, Self::MAX), "the light's width").map(Self)
    }
}

/// How long the card's numbers stand before they change again: [CardUpdate::MIN] to [CardUpdate::MAX].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u16", into = "u16")]
pub struct CardUpdate(#[schemars(with = "u16")] Millis<u16>);

impl CardUpdate {
    /// The least: any faster and the numbers blur.
    pub const MIN: Millis<u16> = Millis::new(50);
    /// The most.
    pub const MAX: Millis<u16> = Millis::new(1000);

    /// The time.
    pub const fn millis(self) -> Millis<u16> {
        self.0
    }
}

impl Default for CardUpdate {
    fn default() -> Self {
        Self(Millis::new(200))
    }
}

impl From<CardUpdate> for u16 {
    fn from(update: CardUpdate) -> Self {
        update.0.get()
    }
}

impl TryFrom<u16> for CardUpdate {
    type Error = String;

    fn try_from(ms: u16) -> Result<Self, String> {
        let time = Millis::new(ms);
        if (Self::MIN..=Self::MAX).contains(&time) {
            Ok(Self(time))
        } else {
            Err(format!("the card's numbers stand {} to {} ms, not {ms}", Self::MIN.get(), Self::MAX.get()))
        }
    }
}

/// The most samples an XY view draws of a run: [XySamplesMax::MIN] to [XySamplesMax::MAX].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u32", into = "u32")]
pub struct XySamplesMax(#[schemars(with = "u32")] Count<Sample, u32>);

impl XySamplesMax {
    /// The least.
    pub const MIN: u32 = 1_000;
    /// The most: 4 GB of memory.
    pub const MAX: u32 = 200_000_000;

    /// The number of samples.
    pub const fn samples(self) -> Count<Sample, u32> {
        self.0
    }
}

impl Default for XySamplesMax {
    fn default() -> Self {
        Self(Count::new(8_000_000))
    }
}

impl From<XySamplesMax> for u32 {
    fn from(max: XySamplesMax) -> Self {
        max.0.get()
    }
}

impl TryFrom<u32> for XySamplesMax {
    type Error = String;

    fn try_from(samples: u32) -> Result<Self, String> {
        if (Self::MIN..=Self::MAX).contains(&samples) {
            Ok(Self(Count::new(samples)))
        } else {
            Err(format!("an XY view draws at most {} to {} samples, not {samples}", Self::MIN, Self::MAX))
        }
    }
}

/// Which levels a spectrogram's colours cover; what is fainter takes the lowest colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpectrogramLevels {
    /// Every level it holds.
    All,
    /// From the average level of its quietest area up.
    Quietest,
    /// From the average level of its quietest area up, at most 60 dB below its top.
    #[serde(rename = "60 dB")]
    Db60,
    /// From the average level of its quietest area up, at most 80 dB below its top.
    #[serde(rename = "80 dB")]
    Db80,
    /// From the average level of its quietest area up, at most 90 dB below its top.
    #[serde(rename = "90 dB")]
    Db90,
    /// From the average level of its quietest area up, at most 120 dB below its top.
    #[serde(rename = "120 dB")]
    #[default]
    Db120,
}

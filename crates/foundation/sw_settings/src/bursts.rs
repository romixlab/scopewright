//! The settings of the bursts lanes (TL-15): the named presets of the thresholds their menu offers.

use crate::UnreadValue;
use exact_units::prefix::Deci;
use exact_units::units::{Decibel, Sample};
use exact_units::{Count, Fixed, Micros};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A level or a ratio in tenths of a decibel.
pub type Db = Fixed<Decibel, Deci, i16>;

/// The bursts lanes: what their menu offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BurstsSettings {
    /// The named presets of the thresholds a bursts lane's menu applies. The first is "Ice crackle", for cracks of ice
    /// in a liquid: short clicks over a loud background.
    #[serde(deserialize_with = "crate::bursts_read::presets")]
    #[schemars(with = "Vec<BurstsPreset>")]
    pub presets: Vec<BurstsPreset>,
}

impl Default for BurstsSettings {
    fn default() -> Self {
        Self {
            presets: vec![
                BurstsPreset {
                    name: "Ice crackle".to_owned(),
                    channel: 0,
                    short: Micros::new(100),
                    long: Micros::new(250_000),
                    level: None,
                    ratio: Some(Thresholds::db(15, 6)),
                    gap: Micros::new(3_000),
                    longest: Micros::new(100_000),
                    fft: Count::new(512),
                    unread: Vec::new(),
                },
                BurstsPreset::clicks(),
            ],
        }
    }
}

/// A criterion's two thresholds: a burst starts where its value reaches `on` and may end under `off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Thresholds {
    /// Where a burst starts, as "12 dB".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub on: Db,
    /// Where a burst may end, at most `on`, as "6 dB".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub off: Db,
}

impl Thresholds {
    /// `on` and `off` in whole decibels.
    pub const fn db(on: i16, off: i16) -> Self {
        Self {
            on: Db::new(on.saturating_mul(10)),
            off: Db::new(off.saturating_mul(10)),
        }
    }
}

/// A named set of the thresholds: how a bursts lane finds its bursts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BurstsPreset {
    /// What the menu calls it, at most 64 bytes.
    pub name: String,
    /// The input's channel read, from 0.
    pub channel: u32,
    /// The time constant of the envelope, as "250 us".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub short: Micros<u32>,
    /// The time constant of the background, as "500 ms": no burst starts for this long after the input starts.
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub long: Micros<u32>,
    /// The envelope's level over full scale, in dB; absent: no level criterion.
    pub level: Option<Thresholds>,
    /// The envelope over the background, in dB; absent: no ratio criterion.
    pub ratio: Option<Thresholds>,
    /// How long a criterion stays under its `off` before a burst ends, as "5 ms".
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub gap: Micros<u32>,
    /// The longest burst, as "1 s": one this long is cut there.
    #[serde(with = "exact_units::serde::with_unit")]
    #[schemars(with = "String")]
    pub longest: Micros<u32>,
    /// Points of the frames a burst's spectral centroid is found over: a power of two from 16 to 65536.
    // spirit-level: allow(exact-units-bounds) a power of two no bound says; the session leaves out a preset out of range
    #[schemars(with = "u32")]
    pub fft: Count<Sample, u32>,
    /// The values its file has and that could not be read; the default stands in for each.
    #[serde(skip)]
    pub unread: Vec<UnreadValue>,
}

impl BurstsPreset {
    /// The preset "Clicks": what a new bursts lane starts with, and the default of each value.
    pub(crate) fn clicks() -> Self {
        Self {
            name: "Clicks".to_owned(),
            channel: 0,
            short: Micros::new(250),
            long: Micros::new(500_000),
            level: Some(Thresholds::db(-70, -76)),
            ratio: Some(Thresholds::db(12, 6)),
            gap: Micros::new(5_000),
            longest: Micros::new(1_000_000),
            fft: Count::new(256),
            unread: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Settings, tool};
    use vc_settings::Layer;

    #[test]
    fn a_preset_reads_its_times_and_levels_with_their_units() {
        let file = "[[bursts.presets]]\nname = \"Hits\"\nchannel = 1\nshort = \"0.5 ms\"\nlong = \"2 s\"\n\
                    ratio = { on = \"9.5 dB\", off = \"3 dB\" }\ngap = \"10 ms\"\nlongest = \"250 ms\"\nfft = 1024\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        let [hits] = &loaded.settings.bursts.presets[..] else {
            panic!("{:?}", loaded.settings.bursts)
        };
        assert_eq!((hits.name.as_str(), hits.channel, hits.short.get(), hits.long.get()), ("Hits", 1, 500, 2_000_000));
        let ratio = hits.ratio.expect("a ratio");
        assert_eq!((ratio.on.get(), ratio.off.get(), hits.level), (95, 30, None));
        assert_eq!((hits.gap.get(), hits.longest.get(), hits.fft.get()), (10_000, 250_000, 1024));
    }

    #[test]
    fn the_presets_start_with_ice_crackle() {
        let names: Vec<_> = Settings::default().bursts.presets.into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Ice crackle", "Clicks"]);
    }
}

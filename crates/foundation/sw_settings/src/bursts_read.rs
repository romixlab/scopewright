//! How the bursts presets are read: each value alone, so one that cannot be read does not lose the others (PLAT-18).
//!
//! The layers take a bad value out by its key, and the key of a list is the whole list. So [presets] never fails over a
//! value inside a preset: the default stands in for it, and the preset says so in [BurstsPreset::unread]. A command that
//! refuses bad values reads the presets with [presets_tool], which fails over each.

use crate::{BurstsPreset, BurstsSettings, TOOL, Thresholds};
use exact_units::Count;
use exact_units::serde::with_unit;
use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use vc_settings::{Problem, ProblemKind, Tool};

/// The key of the presets.
const PRESETS: &str = "bursts.presets";

/// A value of a preset that could not be read. The default stands in for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadValue {
    /// Its key: in the preset, `ratio.on`; from [BurstsSettings::unread] the whole key, `bursts.presets.0.ratio.on`.
    pub key: String,
    /// Why it could not be read.
    pub why: String,
}

impl core::fmt::Display for UnreadValue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "`{}`: {}", self.key, self.why)
    }
}

impl BurstsSettings {
    /// The values of the presets that could not be read, each with its whole key.
    pub fn unread(&self) -> impl Iterator<Item = UnreadValue> {
        let of_preset = |(at, preset): (usize, &BurstsPreset)| {
            let whole = |value: &UnreadValue| UnreadValue {
                key: format!("{PRESETS}.{at}.{}", value.key),
                why: value.why.clone(),
            };
            preset.unread.iter().map(whole).collect::<Vec<_>>()
        };
        self.presets.iter().enumerate().flat_map(of_preset)
    }
}

/// The presets of a list, each value read alone.
///
/// # Errors
///
/// When it is no list of tables.
pub(crate) fn presets<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<BurstsPreset>, D::Error> {
    let written = Vec::<Value>::deserialize(from)?;
    let preset = |value: &Value| match value {
        Value::Object(fields) => Ok(BurstsPreset::deserialize(value).unwrap_or_else(|_| by_value(fields))),
        _ => Err(D::Error::custom(format_args!("a preset is a table, not {value}"))),
    };
    written.iter().map(preset).collect()
}

/// The preset of `fields`, some of which cannot be read.
fn by_value(fields: &Map<String, Value>) -> BurstsPreset {
    let instead = BurstsPreset::clicks();
    let mut of = ByValue { fields, within: "", unread: Vec::new() };
    BurstsPreset {
        name: of.value("name", String::deserialize, "Unnamed".to_owned()),
        channel: of.value("channel", u32::deserialize, instead.channel),
        short: of.value("short", with_unit::deserialize, instead.short),
        long: of.value("long", with_unit::deserialize, instead.long),
        level: of.criterion("level", instead.level),
        ratio: of.criterion("ratio", instead.ratio),
        gap: of.value("gap", with_unit::deserialize, instead.gap),
        longest: of.value("longest", with_unit::deserialize, instead.longest),
        fft: of.value("fft", Count::deserialize, instead.fft),
        unread: of.unread,
    }
}

/// Reads the values of a table one by one, and keeps which it could not.
struct ByValue<'w> {
    fields: &'w Map<String, Value>,
    /// The key of the table in its preset; empty for the preset itself.
    within: &'static str,
    unread: Vec<UnreadValue>,
}

impl<'w> ByValue<'w> {
    /// The value at `key` as `read` reads it; `instead` where it is missing or not read.
    fn value<T>(&mut self, key: &str, read: impl FnOnce(&'w Value) -> Result<T, serde_json::Error>, instead: T) -> T {
        let why = match self.fields.get(key).map(read) {
            Some(Ok(value)) => return value,
            Some(Err(error)) => error.to_string(),
            None => "it is missing".to_owned(),
        };
        self.lose(key, why);
        instead
    }

    /// The thresholds at `key`, each read alone; none where the key is left out, which is no criterion.
    fn criterion(&mut self, key: &'static str, instead: Option<Thresholds>) -> Option<Thresholds> {
        let written = self.fields.get(key)?;
        let (Some(fields), Some(default)) = (written.as_object(), instead) else {
            self.lose(key, format!("it is a table with `on` and `off`, not {written}"));
            return instead;
        };
        let mut of = ByValue { fields, within: key, unread: Vec::new() };
        let read = Thresholds {
            on: of.value("on", with_unit::deserialize, default.on),
            off: of.value("off", with_unit::deserialize, default.off),
        };
        self.unread.append(&mut of.unread);
        Some(read)
    }

    fn lose(&mut self, key: &str, why: String) {
        let key = if self.within.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.within)
        };
        self.unread.push(UnreadValue { key, why });
    }
}

/// The bursts presets alone, read so that one bad value fails: for a command that refuses bad values.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct PresetsAlone {
    /// The bursts lanes.
    bursts: Strict,
}

/// [BurstsSettings], each bad value an error.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Strict {
    /// The named presets of the thresholds a bursts lane's menu applies.
    presets: Vec<BurstsPreset>,
}

impl Default for Strict {
    fn default() -> Self {
        Self { presets: BurstsSettings::default().presets }
    }
}

impl PresetsAlone {
    /// Whether `problem` is a bad value of the presets. The other problems of their layers are those of the settings.
    pub fn is_bad_value(problem: &Problem) -> bool {
        let inside = problem.key.strip_prefix(PRESETS);
        problem.kind == ProblemKind::BadValue && inside.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }
}

/// The presets of [tool](crate::tool)'s files, variables and flags as [PresetsAlone] reads them.
pub fn presets_tool(version: &str) -> Tool<PresetsAlone> {
    Tool::new(TOOL, version)
}

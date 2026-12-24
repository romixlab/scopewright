//! How exported files are written where the project, or the export itself, sets nothing of its own (FILE-15).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How exported files are written where the project sets nothing of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ExportsSettings {
    /// What stands between two values of a CSV file: `"comma"`, `"semicolon"` or `"tab"`.
    pub separator: ExportSeparator,
    /// The sign before a number's decimals in a text file: `"point"` or `"comma"`.
    pub decimal: ExportDecimal,
    /// How a line of a text file ends: `"lf"` or `"crlf"`.
    pub line_end: ExportLineEnd,
    /// Where a column's unit is written: with its name, `"header"`, in a row of its own, `"row"`, or `"none"`.
    pub units: ExportUnits,
    /// How a time is written: seconds from the start, `"relative"`, date and time in UTC, `"absolute"`, or `"ticks"`.
    pub time: ExportTime,
    /// Decimals of a number: `"all"` it has, which reads back the same, or `{ fixed = 3 }`, rounded to 0 to 17.
    pub digits: ExportDigits,
    /// Whether a file says where its data comes from: project, track, parameters, version of the app.
    pub provenance: Provenance,
}

/// Whether a file says where its data comes from; on at first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Provenance(pub bool);

impl Default for Provenance {
    fn default() -> Self {
        Self(true)
    }
}

/// What stands between two values of a CSV file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportSeparator {
    /// A comma.
    #[default]
    Comma,
    /// A semicolon, which spreadsheets of countries with a decimal comma read.
    Semicolon,
    /// A tab.
    Tab,
}

/// The sign before a number's decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportDecimal {
    /// 1.5
    #[default]
    Point,
    /// 1,5
    Comma,
}

/// How a line of a text file ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExportLineEnd {
    /// Line feed.
    #[default]
    Lf,
    /// Carriage return and line feed, as Windows has it.
    CrLf,
}

/// Where a column's unit is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportUnits {
    /// With the name, in brackets.
    #[default]
    Header,
    /// In a row of its own under the names.
    Row,
    /// Nowhere.
    None,
}

/// How a time is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportTime {
    /// Seconds from the start of what is exported.
    #[default]
    Relative,
    /// Date and time in UTC.
    Absolute,
    /// Ticks of the clock, as recorded.
    Ticks,
}

/// Decimals of a number that is not whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportDigits {
    /// As many as the value has.
    #[default]
    All,
    /// So many, rounded.
    Fixed(#[schemars(range(max = 17))] Decimals),
}

/// Decimals written of a number, at most [Decimals::MAX].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u8", into = "u8")]
pub struct Decimals(u8);

impl Decimals {
    /// The most: those of the longest 64-bit float.
    pub const MAX: u8 = 17;

    /// How many.
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<Decimals> for u8 {
    fn from(decimals: Decimals) -> Self {
        decimals.0
    }
}

impl TryFrom<u8> for Decimals {
    type Error = String;

    fn try_from(decimals: u8) -> Result<Self, String> {
        if decimals <= Self::MAX {
            Ok(Self(decimals))
        } else {
            Err(format!("a number has at most {} decimals, not {decimals}", Self::MAX))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ExportDecimal, ExportDigits, ExportLineEnd, ExportSeparator, ExportsSettings};
    use vc_settings::Layer;

    #[test]
    fn a_file_sets_how_exports_are_written() {
        let file =
            "[exports]\nseparator = \"semicolon\"\ndecimal = \"comma\"\nline_end = \"crlf\"\ndigits = { fixed = 3 }\nprovenance = false\n";
        let loaded = crate::tool("0.0.0")
            .layers()
            .text(Layer::User, "/u/scopewright.toml", file)
            .load()
            .expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let exports = loaded.settings.exports;
        assert_eq!((exports.separator, exports.decimal), (ExportSeparator::Semicolon, ExportDecimal::Comma));
        assert_eq!(exports.line_end, ExportLineEnd::CrLf);
        assert!(matches!(exports.digits, ExportDigits::Fixed(decimals) if decimals.get() == 3), "{exports:?}");
        assert!(!exports.provenance.0, "left out");
        assert_eq!(exports.units, ExportsSettings::default().units, "the default stays");
    }

    #[test]
    fn more_decimals_than_a_float_has_are_refused() {
        let file = "[exports]\ndigits = { fixed = 18 }\n";
        let loaded = crate::tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load();
        let refused = loaded.map_or(true, |loaded| !loaded.problems.is_empty() && loaded.settings.exports.digits == ExportDigits::All);
        assert!(refused, "18 decimals");
    }
}

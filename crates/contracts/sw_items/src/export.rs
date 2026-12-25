//! How a project's data is exported (FILE-15): a user item of the project, whose settings go before the program's own.
//!
//! The item is about the whole project, without anchors; one item per project, put again as the settings change. What
//! one export takes, its channels and span, is not kept here.

use ww_api::prelude::*;

/// The path of [`ExportGroups`] in [`ITEMS_CRATE`](crate::ITEMS_CRATE).
pub const EXPORT_GROUPS_PATH: &str = "ExportGroups";
/// Longest text of the settings of a project or a command, in bytes: 64 KiB.
pub const EXPORT_SETTINGS_MAX: usize = 65_536;

/// How a project's data is exported.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct ExportGroups<'i> {
    /// A JSON object by the id of a settings group, each an object of the fields set: `{"eventfull.values":
    /// {"decimals": 3}}`. A field left out is the program's; a group of a module this version does not have is kept.
    pub groups: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
}

/// What stands between two values of a text table.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportSeparator {
    /// A comma.
    Comma,
    /// A semicolon, which spreadsheets of countries with a decimal comma read.
    Semicolon,
    /// A tab.
    Tab,
}

/// The sign before a number's decimals.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportDecimal {
    /// 1.5
    Point,
    /// 1,5
    Comma,
}

/// How a line of a text file ends.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportLineEnd {
    /// Line feed: Linux, macOS and most programs.
    Lf,
    /// Carriage return and line feed: Windows.
    CrLf,
}

/// Where a column's unit is written.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportUnits {
    /// With the name, in brackets: "Frequency (Hz)".
    Header,
    /// In a row of its own under the names.
    Row,
    /// Nowhere.
    None,
}

/// How a time is written.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportTime {
    /// Seconds from the start of what is exported.
    Relative,
    /// Date and time in UTC.
    Absolute,
    /// Ticks of the clock, as recorded.
    Ticks,
}

/// Decimals of a number that is not whole.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportDigits {
    /// As many as the value has: it reads back the same.
    All,
    /// So many, rounded.
    Fixed(u8),
}

/// How 0.36 kept what a project's exports are like. Nothing writes or reads it any more, [`ExportGroups`] took its place;
/// it stays as saved types are never removed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default))]
pub struct ExportSettings {
    /// What stands between two values.
    pub separator: Option<ExportSeparator>,
    /// The sign before a number's decimals.
    pub decimal: Option<ExportDecimal>,
    /// How a line ends.
    pub line_end: Option<ExportLineEnd>,
    /// Where a column's unit is written.
    pub units: Option<ExportUnits>,
    /// How a time is written.
    pub time: Option<ExportTime>,
    /// Decimals of a number.
    pub digits: Option<ExportDigits>,
    /// Whether the file says where its data comes from: project, track, parameters, version of the app.
    pub provenance: Option<bool>,
}

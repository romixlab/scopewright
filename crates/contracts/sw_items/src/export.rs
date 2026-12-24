//! How a project's data is exported (FILE-15): a user item of the project, whose settings go before the program's own.
//!
//! The item is about the whole project, without anchors; one item per project, put again as the settings change. What
//! one export takes, its channels and span, is not kept here.

use ww_api::prelude::*;

/// The type's path in [`ITEMS_CRATE`](crate::ITEMS_CRATE): `sw_items::ExportSettings`.
pub const EXPORT_SETTINGS_PATH: &str = "ExportSettings";
/// Longest text of the settings of a project or a command, in bytes: 64 KiB.
pub const EXPORT_SETTINGS_MAX: usize = 65_536;

/// How a project's data is exported.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct ExportSettings<'i> {
    /// A JSON object by the id of a settings group, each an object of the fields set: `{"eventfull.values":
    /// {"decimals": 3}}`. A field left out is the program's; a group of a module this version does not have is kept.
    pub groups: MaxLen<&'i str, EXPORT_SETTINGS_MAX>,
}

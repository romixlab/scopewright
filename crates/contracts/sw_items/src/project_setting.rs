//! A setting a project brings with it (DATA-11): the value at the path `settings/<key>`, for everyone who opens it.
//!
//! The payload is a [ProjectSetting] in `shrink_wrap` bytes. A project comes from anyone: whether a key may be set by one, and
//! whether it takes the value, is decided by who reads it.

use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const PROJECT_SETTING_PATH: &str = "project_setting::ProjectSetting";

/// Longest value, in bytes of TOML: 128 KiB, room for the export settings of every module.
pub const STORED_SETTING_MAX: usize = 131_072;

/// A setting of a project.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated ProjectSettingOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProjectSetting<'i> {
    /// Its value as TOML: `true`, `"dark"`, `[1, 2]`.
    pub value: MaxLen<&'i str, STORED_SETTING_MAX>,
}

/// The value that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<std::string::String> {
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
    if krate != crate::ITEMS_CRATE || path != PROJECT_SETTING_PATH {
        return None;
    }
    ProjectSettingOwned::from_ww_bytes_owned(value).ok().map(|setting| setting.value.into_inner())
}

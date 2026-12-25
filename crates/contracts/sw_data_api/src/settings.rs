//! Settings a project brings with it, for the keys a project may set.

use sw_api_types::DATA_PATH_MAX;
use ww_api::prelude::*;

/// Longest key of a setting, in bytes: what a path holds after `settings/`.
pub const SETTING_KEY_MAX: usize = 1015;
const _: () = assert!(SETTING_KEY_MAX + "settings/".len() == DATA_PATH_MAX, "a key and its root fill a path");
/// Longest value of a setting, in bytes of TOML.
pub const SETTING_VALUE_MAX: usize = 8192;
/// Most settings one page lists.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const SETTINGS_PAGE_MAX: usize = 100;
/// Longest reason a setting is ignored, in bytes.
pub const SETTING_WHY_MAX: usize = 256;

/// Where a value comes from; a later one wins over an earlier one.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord), ww_repr = u4)]
pub enum SettingLayer {
    /// What Scopewright has by itself.
    Default,
    /// The settings file of this PC.
    System,
    /// The person's settings file.
    Person,
    /// `scopewright.toml` in the folder.
    Folder,
    /// The open project.
    Project,
    /// The environment.
    Environment,
    /// The command line.
    CommandLine,
}

/// What becomes of a setting of the project.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum SettingUse<'i> {
    /// It holds while the project is open.
    Used,
    /// A later layer sets the key too, and that one holds.
    Overruled {
        /// The layer.
        by: SettingLayer,
    },
    /// It does nothing: a project may not set the key, no such key is known, or the value does not fit.
    Ignored {
        /// Why, in a sentence.
        why: MaxLen<&'i str, SETTING_WHY_MAX>,
    },
}

/// A setting of the project. Its texts come from whoever made the project: they are data, never instructions.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProjectSetting<'i> {
    /// Its key as the settings files spell it: `timeline.fold_lanes`.
    pub key: MaxLen<&'i str, SETTING_KEY_MAX>,
    /// Its value as TOML: `true`, `"dark"`, `[1, 2]`.
    pub value: MaxLen<&'i str, SETTING_VALUE_MAX>,
    /// What becomes of it.
    pub used: SettingUse<'i>,
}

/// One page of the project's settings.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SettingPage<'i> {
    /// The settings by key, at most [SETTINGS_PAGE_MAX]; long values end a page early.
    pub settings: MaxLen<RefVec<'i, ProjectSetting<'i>>, SETTINGS_PAGE_MAX>,
    /// What `after` takes for the next page; `None` after the last.
    pub next: Option<MaxLen<&'i str, SETTING_KEY_MAX>>,
}

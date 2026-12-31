//! Why a module that writes files is not taken.

use eventfull_module_host::ModelError;

/// Why a module is not taken.
#[derive(Debug)]
pub enum ModuleError {
    /// What it says about itself is no wire value.
    Shape(ww_api::shrink_wrap::Error),
    /// It serves no export formats this version reads.
    Formats(String),
    /// The settings of a group do not read.
    Group {
        /// The group.
        id: String,
        /// Why.
        error: ModelError,
    },
}

impl core::fmt::Display for ModuleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Shape(e) => write!(f, "the module's description is not read: {e:?}"),
            Self::Formats(why) => write!(f, "the module's formats are not read: {why}"),
            Self::Group { id, error } => write!(f, "the settings of {id} are not read: {error}"),
        }
    }
}

impl core::error::Error for ModuleError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Group { error, .. } => Some(error),
            Self::Shape(_) | Self::Formats(_) => None,
        }
    }
}

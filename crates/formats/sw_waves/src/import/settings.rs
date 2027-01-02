//! What a person or an agent chooses of a file.

use eventfull_reader_module::Group;
use shrink_wrap::prelude::*;
use sw_items::wave::{WAVE_PATH_MAX, WAVE_SCOPES_MAX};

/// The id of the settings: that of the module, a dot and a word.
pub const SCOPES_GROUP: &str = "tech.vhrd.scopewright-readers.waves";
/// The field of the settings with the scopes.
pub const SCOPES_FIELD: &str = "scopes";

/// What is taken in of a file with waveforms, of any format.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct WaveSettings<'i> {
    /// The scopes whose signals are taken in, with those inside them, each by its path: `top.cpu`. Empty for all. The banks
    /// take as many signals as the names of them fit into 2.5 MiB; of those that are a track each, at most 1,000 are taken in.
    pub scopes: RefVec<'i, &'i str>,
}

impl Group for WaveSettingsOwned {
    const ID: &'static str = SCOPES_GROUP;
    const LABEL: &'static str = "Waveforms";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::WaveSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        if self.scopes.len() > WAVE_SCOPES_MAX {
            return Err((SCOPES_FIELD, format!("At most {WAVE_SCOPES_MAX} scopes can be picked. Pick one around them.")));
        }
        match self.scopes.iter().find(|path| path.is_empty() || path.len() > WAVE_PATH_MAX) {
            Some(_) => Err((SCOPES_FIELD, format!("A scope is named by 1 to {WAVE_PATH_MAX} bytes: top.cpu"))),
            None => Ok(()),
        }
    }
}

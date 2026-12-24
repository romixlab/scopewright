//! A part of a device's API this app cannot see into: the device sent the trait's name, not its definition, and no API
//! snapshot of this app has it.
//!
//! A hole closes its own branch alone. Whatever walks an API skips it, or shows it by what [Hole] says.

use core::fmt;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelLocationOwned};

/// A trait whose definition this app does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hole {
    /// The trait with its crate and that crate's version: "acme_api::Pump of acme_api 0.3.1".
    pub named: String,
}

impl fmt::Display for Hole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { named } = self;
        write!(
            f,
            "this app does not know the definition of {named}. A newer Scopewright may know it, and so would firmware \
             that sends the definition with its API"
        )
    }
}

impl core::error::Error for Hole {}

/// The hole `item` leads into; `None` for an item that is no trait, or whose trait `model` defines.
pub fn hole_of(item: &ApiItemOwned, model: &ApiBundleOwned) -> Option<Hole> {
    let ApiItemKindOwned::Trait { trait_idx, .. } = &item.kind else {
        return None;
    };
    let at = usize::try_from(trait_idx.0).ok()?;
    let named = match model.traits.get(at)? {
        ApiLevelLocationOwned::InLine { .. } => return None,
        ApiLevelLocationOwned::SkippedFullVersion { crate_idx, trait_name, .. } => match model.crate_version(crate_idx.0) {
            Ok(from) => {
                let (krate, version) = (&from.crate_id, &from.version);
                let (major, minor, patch) = (version.major.0, version.minor.0, version.patch.0);
                format!("{krate}::{trait_name} of {krate} {major}.{minor}.{patch}")
            }
            Err(_no_such_crate) => format!("the trait {trait_name}"),
        },
        ApiLevelLocationOwned::SkippedCompactVersion { version, trait_id, .. } => {
            format!("the trait {} of the API {}", trait_id.0, version.gid.id.0)
        }
    };
    Some(Hole { named })
}

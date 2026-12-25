//! Which project entries no save has sealed yet.

use sw_api_types::eventfull_core::ProjectRef;

/// The project entries of actors that no save has sealed yet: the first of them and the last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unsaved {
    /// The first.
    pub(crate) first: ProjectRef,
    /// The last.
    pub(crate) last: ProjectRef,
}

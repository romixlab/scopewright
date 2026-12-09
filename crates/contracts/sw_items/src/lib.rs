//! Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register
//! accesses, decoded fields, acts on the Who track.
//!
//! An item type is named as eventfull names one, by crate and path ([ITEMS_CRATE] and the type's path). Written so
//! far: the [act] on hardware, a span item of the Who track (AI-8).

#![no_std]

/// The crate that names every item type here: the first half of an eventfull item type.
pub const ITEMS_CRATE: &str = "sw_items";

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 2;

pub mod act {
    //! One act on hardware: a span item of a tape's Who track, from the call's start to its answer.
    //!
    //! The payload is an [Act], `sw_api_types::ActView`, in shrink_wrap bytes. It holds its span too, so an act read alone, without the
    //! item's times, is whole.

    pub use sw_api_types::ActView as Act;
    #[cfg(feature = "std")]
    pub use sw_api_types::ActViewOwned as ActOwned;

    /// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::Act`.
    pub const ACT_PATH: &str = "Act";
    /// The label of every Who track; each actor's track adds its name as the dimension [ACTOR_DIMENSION].
    pub const WHO_LABEL: &str = "Who";
    /// The dimension that tells one actor's Who track from another's: the actor's name.
    pub const ACTOR_DIMENSION: &str = "actor";
}

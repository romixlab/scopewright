//! What a signal file makes of the frames of a CAN bus (CAN-6): a [CanMessage] per frame with its signals, and the value of
//! one signal, held until the next.
//!
//! Every type here is stored on tapes, so the crate is on a stable wire line ([WIRE], `w1.0` or later) and changes only as
//! wire_weaver's evolution rules allow (its docs, `evolution/versions.md`). A writer names the crate by [ITEMS].

#![cfg_attr(not(feature = "std"), no_std)]

pub mod definitions;
mod message;

pub use message::{
    CAN_BUS_DIMENSION, CAN_LABEL, CAN_LABEL_MAX, CAN_MESSAGE_PATH, CAN_NAME_MAX, CAN_SIGNALS_MAX, CAN_UNIT_MAX, CanMessage, CanProblem,
    CanSignal, RawNumber, SIGNAL_NUMBER_PATH, SIGNAL_QUANTITY_PATH, SIGNAL_STATE_PATH, SignalNumber, SignalQuantity, SignalState,
};
#[cfg(feature = "std")]
pub use message::{CanMessageOwned, CanSignalOwned, SignalQuantityOwned, SignalStateOwned};

use sw_items::ItemCrate;
use ww_api::ww_version::{FullVersion, WireVersion};

/// The crate that names every item type here: the first half of an eventfull item type.
pub const ITEMS_CRATE: &str = "sw_can_items";

/// The crate's name and version, as a track names the crate of its item type.
pub const ITEMS_VERSION: FullVersion<'static> = ww_api::full_version!();

/// The wire version of every item type here, as `[package.metadata.wire_weaver]` in `Cargo.toml` declares it.
pub const WIRE: WireVersion = ww_api::wire_version!();

/// This crate, as a track and a run name it.
pub const ITEMS: ItemCrate = ItemCrate {
    version: ITEMS_VERSION,
    wire: WIRE,
    hash: &definitions::SOURCE_API_HASH,
    bundle: definitions::SOURCE_BUNDLE,
};

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

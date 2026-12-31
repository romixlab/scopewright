//! USB packets (NET-9): what the header of each packet of a USB capture says.
//!
//! The packets themselves are frames of `sw_net_items` with a link type of USB, so a capture of USB is read, shown and
//! filtered as any other. A [Usb] is an instant item of the track of their headers and names its frame by the number.
//!
//! A system tells of a transfer twice: once as a program hands it over, once as it is over. Both are packets of the
//! capture, and [Usb::transfer] is what the two share.
//!
//! Every type here is stored on tapes, so the crate is on a stable wire line ([WIRE], `w1.0` or later) and changes only as
//! wire_weaver's evolution rules allow (its docs, `evolution/versions.md`). A writer names the crate by [ITEMS].

#![cfg_attr(not(feature = "std"), no_std)]

pub mod definitions;
mod packet;
mod setup;
mod status;

pub use packet::{USB_PATH, Usb, UsbEndpoint, UsbPhase, UsbTransfer};
pub use setup::UsbSetup;
pub use status::UsbStatus;

use sw_items::ItemCrate;
use ww_api::ww_version::{FullVersion, WireVersion};

/// The crate that names every item type here: the first half of an eventfull item type.
pub const ITEMS_CRATE: &str = "sw_usb_items";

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

//! The item it writes, which is of another crate, and the definitions a run carries for it.

use sw_decode_api::{ItemType, Port};
use sw_items::ItemCrate;
use ww_api::prelude::*;
use ww_api::ww_version::WireVersion;
use ww_si::Second;
use ww_uart::{RxChunk, UART_FULL_GID};

// SOURCE_BUNDLE holds every definition [UartItems] reaches, those of ww_uart too: ww_uart has no bundle of its own.
ww_api::source_bundle!();

/// What [SOURCE_BUNDLE] is made from, so that it defines the characters. No value of it is written.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone))]
pub struct UartItems<'i> {
    /// The type of [`RxChunk::end`], which a character here leaves out.
    ///
    /// `source_bundle!` reads the crates this one names and those that these name, and no further. The number inside a
    /// [Second] is a crate further than `ww_uart` reaches, so `ww_si` is named here.
    pub end: Option<Second>,
    /// A character.
    pub character: RxChunk<'i>,
}

/// The wire version `ww_uart` declares in its `Cargo.toml`, which it exports nowhere.
const UART_WIRE: WireVersion = WireVersion::new(2, 0);

/// `ww_uart`, as a track and a run name it.
const UART_ITEMS: ItemCrate = ItemCrate {
    version: UART_FULL_GID,
    wire: UART_WIRE,
    hash: &SOURCE_API_HASH,
    bundle: SOURCE_BUNDLE,
};

/// The output: one item for each character, a chunk of one byte.
pub const CHARACTERS: Port = Port::linked("characters", ItemType::of(&UART_ITEMS, "RxChunk"));

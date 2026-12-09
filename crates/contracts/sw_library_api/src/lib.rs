//! Library commands: the decoders and register maps the app knows.
//!
//! [LibraryApi] is the `library` area of the command API root (`sw_api`). `sw_decode` and `sw_regmap` do the
//! work. Writing to the library waits.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::LimitError;
use ww_api::prelude::*;

/// Most decoders listed.
pub const DECODERS_MAX: usize = 256;
/// Most register maps listed.
pub const REGMAPS_MAX: usize = 256;
/// Most registers one page holds.
pub const REGISTERS_PAGE_MAX: usize = 64;
/// Most inputs or outputs of a decoder.
pub const PORTS_MAX: usize = 16;
/// Longest id, in bytes: "i2c", "ina228".
pub const ID_MAX: usize = 64;
/// Longest name, in bytes.
pub const NAME_MAX: usize = 64;
/// Longest description, in bytes.
pub const DESCRIPTION_MAX: usize = 256;
/// Largest model of a decoder's parameters type, in bytes.
pub const PARAMS_MODEL_MAX: usize = 16_384;
/// Length of a decoder parameters type's hash, in bytes.
pub const PARAMS_HASH_LEN: usize = 8;

/// Commands that read the library of decoders and register maps.
#[ww_trait(local = "Library")]
pub trait LibraryApi {
    /// The decoders, at most [DECODERS_MAX].
    #[effect(read)]
    fn decoders() -> Result<MaxLen<RefVec<'i, DecoderInfo<'i>>, DECODERS_MAX>, LibraryError>;

    /// One decoder with its inputs, outputs and the model of its parameters.
    #[effect(read)]
    fn decoder(id: MaxLen<&'i str, ID_MAX>) -> Result<DecoderDetail<'i>, LibraryError>;

    /// The register maps, at most [REGMAPS_MAX].
    #[effect(read)]
    fn regmaps() -> Result<MaxLen<RefVec<'i, RegmapInfo<'i>>, REGMAPS_MAX>, LibraryError>;

    /// One page of a register map's registers, from the register `from` on.
    #[effect(read)]
    fn regmap(id: MaxLen<&'i str, ID_MAX>, from: Option<MaxLen<&'i str, NAME_MAX>>) -> Result<RegmapPage<'i>, LibraryError>;
}

/// A decoder as the library lists it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DecoderInfo<'i> {
    /// Its id.
    pub id: MaxLen<&'i str, ID_MAX>,
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it decodes.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
}

/// An input or output of a decoder.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PortInfo<'i> {
    /// Its name: "sda", "frames".
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// The item type it takes or makes.
    pub item_type: MaxLen<&'i str, NAME_MAX>,
}

/// A decoder in full.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DecoderDetail<'i> {
    /// What the list shows.
    pub info: DecoderInfo<'i>,
    /// Its inputs, at most [PORTS_MAX].
    pub inputs: MaxLen<RefVec<'i, PortInfo<'i>>, PORTS_MAX>,
    /// Its outputs, at most [PORTS_MAX].
    pub outputs: MaxLen<RefVec<'i, PortInfo<'i>>, PORTS_MAX>,
    /// The hash of its parameters type, given back to `session.attach_decoder`.
    pub params_hash: [u8; PARAMS_HASH_LEN],
    /// The wire_weaver model of its parameters type, to turn JSON into the parameters' bytes.
    pub params_model: MaxLen<RefVec<'i, u8>, PARAMS_MODEL_MAX>,
}

/// A register map as the library lists it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegmapInfo<'i> {
    /// Its id.
    pub id: MaxLen<&'i str, ID_MAX>,
    /// The chip it describes.
    pub chip: MaxLen<&'i str, NAME_MAX>,
    /// What it covers.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
}

/// A register of a map.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegisterInfo<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// Its address.
    pub address: u64,
    /// What it holds.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
}

/// One page of a register map.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RegmapPage<'i> {
    /// The map.
    pub map: RegmapInfo<'i>,
    /// The registers, at most [REGISTERS_PAGE_MAX].
    pub registers: MaxLen<RefVec<'i, RegisterInfo<'i>>, REGISTERS_PAGE_MAX>,
    /// The first register of the next page; `None` after the last.
    pub next: Option<MaxLen<&'i str, NAME_MAX>>,
}

/// Why a library command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum LibraryError {
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// No decoder of that id.
    UnknownDecoder,
    /// No register map of that id.
    UnknownRegmap,
    /// No register of that name in the map.
    UnknownRegister,
}
ww_api::api_error!(LibraryError);

/// `Library`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::LibraryApi, local_trait = "Library");
}
#[cfg(feature = "local")]
pub use local::{Library, LibraryDyn};

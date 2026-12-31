//! Library commands: the decoders and register maps there are, the chips that may sit at an I2C address, and the I2C
//! transactions saved per bus.
//!
//! [LibraryApi] is the `library` area of the command API root (`sw_api`). `sw_decode`, `sw_regmap` and `sw_i2c` do
//! the work. Of the library, only the saved I2C lists are written.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::{LimitError, SourceRef};
use ww_api::prelude::*;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

mod boards;
mod registers;
pub use boards::*;
pub use registers::*;

/// Most decoders listed.
pub const DECODERS_MAX: usize = 256;
/// Most register maps listed.
pub const REGMAPS_MAX: usize = 256;
/// Most registers one page holds.
pub const REGISTERS_PAGE_MAX: usize = 64;
/// Most inputs or outputs of a decoder.
pub const PORTS_MAX: usize = 16;
/// Most lines of a decoder.
pub const LINES_MAX: usize = 64;
/// Longest id, in bytes: "i2c", "ina228".
pub const ID_MAX: usize = 64;
/// Longest name, in bytes.
pub const NAME_MAX: usize = 64;
/// Longest description, in bytes.
pub const DESCRIPTION_MAX: usize = 256;
/// Largest model of a decoder's parameters type, in bytes.
pub const PARAMS_MODEL_MAX: usize = 16_384;
/// Longest parameters a decoder starts with, in bytes.
pub const PARAMS_INITIAL_MAX: usize = 4096;
/// Length of a decoder parameters type's hash, in bytes.
pub const PARAMS_HASH_LEN: usize = 8;
/// Most I2C buses with a saved list.
pub const I2C_LISTS_MAX: usize = 256;
/// Most transactions in one saved I2C list.
pub const I2C_TRANSACTIONS_MAX: usize = 64;
/// Most bytes one saved I2C write sends, as many as `ww_i2c` writes in one call.
pub const I2C_WRITE_MAX: usize = 512;
/// Most bytes the write part of a saved I2C write-read sends, as many as `ww_i2c` sends before a repeated start.
pub const I2C_WRITE_READ_MAX: usize = 64;

const _: () = assert!(I2C_WRITE_MAX == ww_i2c::MAX_WRITE_LEN.get() as usize, "a saved write fits one call");
const _: () = assert!(I2C_WRITE_READ_MAX == ww_i2c::MAX_WRITE_READ_LEN.get() as usize, "a saved write-read fits one call");

/// Commands that read the library of decoders and register maps.
#[ww_trait(local = "Library")]
pub trait LibraryApi {
    /// The decoders, at most [DECODERS_MAX].
    #[effect(read)]
    fn decoders() -> Result<MaxLen<RefVec<'i, DecoderInfo<'i>>, DECODERS_MAX>, LibraryError>;

    /// One decoder with its inputs, outputs and the model of its parameters.
    #[effect(read)]
    fn decoder(id: MaxLen<&'i str, ID_MAX>) -> Result<DecoderDetail<'i>, LibraryError>;

    /// The register maps of the caller's project, of this PC and of the app, at most [REGMAPS_MAX], each with its
    /// origin. Of two with one id only the one that is used is listed: the project's before this PC's before the app's.
    #[effect(read)]
    fn regmaps() -> Result<MaxLen<RefVec<'i, RegmapInfo<'i>>, REGMAPS_MAX>, LibraryError>;

    /// One page of a register map's registers, from the register `from` on: how wide each is, how its bytes make a
    /// value and how that value reads.
    #[effect(read)]
    fn regmap(id: MaxLen<&'i str, ID_MAX>, from: Option<MaxLen<&'i str, NAME_MAX>>) -> Result<RegmapPage<'i>, LibraryError>;

    /// The pictures of circuit boards, at most [BOARDS_MAX]: those of the app and those of the caller's project, which
    /// lie in `files/boards/`. Of two with one id only the project's is listed. One that cannot be read is listed with
    /// the reason.
    #[effect(read)]
    fn boards() -> Result<MaxLen<RefVec<'i, BoardInfo<'i>>, BOARDS_MAX>, LibraryError>;

    /// One board with the parts that stand out on it.
    #[effect(read)]
    fn board(id: MaxLen<&'i str, ID_MAX>) -> Result<BoardDetail<'i>, LibraryError>;

    /// One page of the pins of `part` on a board, from the pin with the number `from` on: what each is called, its net,
    /// what it carries and which property of the device tells whether it is live.
    #[effect(read)]
    fn board_pins(
        id: MaxLen<&'i str, ID_MAX>,
        part: MaxLen<&'i str, NAME_MAX>,
        from: Option<MaxLen<&'i str, NAME_MAX>>,
    ) -> Result<BoardPinsPage<'i>, LibraryError>;

    /// The chips that may sit at the 7-bit I2C address `address`, from 0x08 to 0x77, at most [CHIPS_AT_MAX]. It is a
    /// guess from a list of usual addresses: only the chip's own answer to a check tells which one it is.
    #[effect(read)]
    fn chips_at(address: u8) -> Result<MaxLen<RefVec<'i, UsualChip<'i>>, CHIPS_AT_MAX>, LibraryError>;

    /// The I2C buses with a saved list, by role and path, at most [I2C_LISTS_MAX].
    #[effect(read)]
    fn i2c_lists() -> Result<MaxLen<RefVec<'i, SourceRef<'i>>, I2C_LISTS_MAX>, LibraryError>;

    /// The list saved for the I2C bus `bus` ("pw0", "i2c\[0\]"); empty when none was saved.
    #[effect(read)]
    fn i2c_list(bus: SourceRef<'i>) -> Result<I2cList<'i>, LibraryError>;

    /// Saves `list` for the I2C bus `bus`, over the list saved before; an empty list deletes it.
    #[effect(persist)]
    fn save_i2c_list(bus: SourceRef<'i>, list: I2cList<'i>) -> Result<(), LibraryError>;
}

/// The transactions saved for one I2C bus, in the order a person arranged them.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct I2cList<'i> {
    /// The transactions, at most [I2C_TRANSACTIONS_MAX].
    pub transactions: MaxLen<RefVec<'i, I2cTransaction<'i>>, I2C_TRANSACTIONS_MAX>,
}

/// A saved I2C transaction: what it is called, the chip it talks to and what it does.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct I2cTransaction<'i> {
    /// What a person called it: "read WHO_AM_I"; may be empty.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// The chip's address, so a list stays readable per chip.
    pub addr: I2cAddress,
    /// A write, a read or a write-read.
    pub kind: I2cTransactionKind<'i>,
}

/// What a saved I2C transaction does on the bus.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum I2cTransactionKind<'i> {
    /// Start, address with the write bit, `data`, stop.
    Write {
        /// The bytes written, at most [I2C_WRITE_MAX].
        data: MaxLen<RefVec<'i, u8>, I2C_WRITE_MAX>,
    },
    /// Start, address with the read bit, `len` bytes, stop.
    Read {
        /// How many bytes to read.
        len: Bytes<u16>,
    },
    /// `write`, a repeated start, then `len` bytes read: a register read.
    WriteRead {
        /// The bytes written first, at most [I2C_WRITE_READ_MAX]: the register's address.
        write: MaxLen<RefVec<'i, u8>, I2C_WRITE_READ_MAX>,
        /// How many bytes to read.
        len: Bytes<u16>,
    },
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

/// A line a decoder reads: a channel of a digital lane.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LineInfo<'i> {
    /// Its name: `sck`.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it is.
    pub description: MaxLen<&'i str, DESCRIPTION_MAX>,
    /// The decoder does not work without it.
    pub needed: bool,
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
    /// The hash of its parameters type, given back to `session.sources.attach_decoder`.
    pub params_hash: [u8; PARAMS_HASH_LEN],
    /// The wire_weaver model of its parameters type, to turn JSON into the parameters' bytes.
    pub params_model: MaxLen<RefVec<'i, u8>, PARAMS_MODEL_MAX>,
    /// The parameters it starts with, as bytes of that type.
    pub params_initial: MaxLen<RefVec<'i, u8>, PARAMS_INITIAL_MAX>,
    /// The lines it reads, at most [LINES_MAX]; one with lines is attached by `session.sources.attach_lines`.
    pub lines: MaxLen<RefVec<'i, LineInfo<'i>>, LINES_MAX>,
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
    /// The role or path names no I2C bus a list can be saved for.
    BadBus,
    /// A saved list could not be read or written.
    Io,
    /// The file of a saved list is no list this version reads.
    NotAList,
    /// No board of that id.
    UnknownBoard,
    /// The files of that board cannot be read; `library.boards` tells why.
    BadBoard,
    /// No part of that reference stands out on the board, or it has no pin of that number.
    UnknownPart,
    /// No chip sits at that address: 0x08 to 0x77 are free for chips.
    BadAddress,
}
ww_api::api_error!(LibraryError);

/// `Library`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::LibraryApi, local_trait = "Library");
}
#[cfg(feature = "local")]
pub use local::{Library, LibraryDyn};

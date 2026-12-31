//! SPI buses: the frames a monitor saw, the transfers of a track told as text, and the calls that send one.
//!
//! [FrameDescriber] tells a frame as a monitor's own track holds it (AI-20). [TransferDescriber] tells an
//! `sw_items::SpiTransfer`, the one type of a transfer whether it was decoded, watched or sent (SPI-1). [bus_call] finds the
//! bus and the method a call of a device names, and [transcribe] makes the transfers of the call and its answer (SPI-3).

mod bus;
mod call;
mod describe;
mod transfer;

pub use bus::{BYTE_WORD, BusCall, Does, bus_call, transcribe};
pub use call::{DATA_MAX, Method, OPS_MAX, WireError, answer, data_args, ops_args, word_of};
pub use describe::{FRAME_CRATE, FRAME_PATH, FrameDescriber};
pub use transfer::{NoteDescriber, TransferDescriber};

/// The crate of the trait an SPI bus serves.
pub const SPI_CRATE: &str = "ww_spi";
/// The trait an SPI bus serves.
pub const SPI_TRAIT: &str = "Spi";

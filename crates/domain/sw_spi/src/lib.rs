//! SPI buses: the frames a monitor saw and the transfers of a track, told as text.
//!
//! [FrameDescriber] tells a frame as a monitor's own track holds it (AI-20). [TransferDescriber] tells an
//! `sw_items::SpiTransfer`, the one type of a transfer whether it was decoded, watched or sent (SPI-1).

mod describe;
mod transfer;

pub use describe::{FRAME_CRATE, FRAME_PATH, FrameDescriber};
pub use transfer::{NoteDescriber, TransferDescriber};

/// The crate of the trait an SPI bus serves.
pub const SPI_CRATE: &str = "ww_spi";
/// The trait an SPI bus serves.
pub const SPI_TRAIT: &str = "Spi";

//! SPI buses: the frames a monitor saw, told as text.
//!
//! [FrameDescriber] tells a frame, from chip select asserted to released, for a person, an agent and a filter (AI-20).

mod describe;

pub use describe::{FRAME_CRATE, FRAME_PATH, FrameDescriber};

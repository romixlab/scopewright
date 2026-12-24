//! CAN buses: frames on a track, send, periodic messages.
//!
//! The model of a bus's frames on the timeline (CAN-2), without egui:
//!
//! - [mod@wire]: how long a classic frame takes on the bus, its stuff bits counted;
//! - [FrameDescriber]: a received frame told as text and fields, for a person, an agent and a filter (AI-20);
//! - [frame_track]: the shape of a bus's frame track, on a run [carrying_frames] that carries the frames' bundle;
//! - [mod@log]: the frames of some buses as a log other programs open (CAN-3).

mod describe;
pub mod log;
mod track;
pub mod wire;

pub use describe::{FRAME_CRATE, FRAME_DATA, FRAME_FD, FRAME_PATH, FRAME_REMOTE, FrameDescriber, ID_FIELD, id_text};
pub use track::{BUS_DIMENSION, FRAME_LABEL, carrying_frames, frame_track};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_devices as _;
use sw_items as _;

//! CAN buses: frames on a track, send, periodic messages.
//!
//! The model of a bus's frames on the timeline (CAN-2), without egui:
//!
//! - [mod@wire]: how long a classic frame takes on the bus, its stuff bits counted;
//! - [FrameDescriber]: a received frame told as text and fields, for a person, an agent and a filter (AI-20);
//! - [item_path], [check], [tx_item]: a bus as the items a host uses, and a frame to send (CAN-7);
//! - [mod@table]: the frames of a bus as the panel shows them (CAN-5);
//! - [mod@signals], [mod@health]: decoded messages and errors on the bus, told as text (CAN-6, CAN-9);
//! - [mod@bench]: what a project keeps of a bus;
//! - [mod@log]: the logs of other programs (CAN-8);
//! - [frame_track]: the shape of a bus's frame track, on a run [carrying_frames] that carries the frames' bundle.

pub mod bench;
mod describe;
pub mod health;
pub mod log;
mod port;
pub mod signals;
pub mod table;
mod track;
pub mod wire;

pub use describe::{FRAME_CRATE, FRAME_DATA, FRAME_FD, FRAME_PATH, FRAME_REMOTE, FrameDescriber, ID_FIELD, id_text, kind_text};
pub use port::{BusItem, CAN_CRATE, CAN_TRAIT, CLASSIC_DATA_MAX, FrameFault, check, data_frame, item_path, tx_item};
pub use track::{BUS_DIMENSION, FRAME_LABEL, carrying_frames, frame_track};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_devices as _;

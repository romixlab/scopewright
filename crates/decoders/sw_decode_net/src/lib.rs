//! Network packets: the headers of each layer, the connections and what is wrong, decoded from captured frames.
//!
//! The input is the frames track of a capture. Each frame is dissected by [sw_dissect]; each header it tells goes to the track
//! of its layer at the frame's time, each trouble to a track of its own. The traffic between two endpoints is counted as
//! one connection, written when the frames end (NET-4).

#![no_std]

extern crate alloc;

mod flows;
mod packets;

use crate::packets::Packets;
use alloc::boxed::Box;
use sw_decode_api::{About, BadParams, DecoderKind, ItemType, Port, no_params};
use sw_net_items::FRAME_PATH;

pub use flows::CONNECTIONS_MAX;

/// The id of the decoder, kept in projects.
pub const ID: &str = "net";
/// The input: the frames of a capture.
pub const FRAMES: Port = Port::linked("frames", ItemType::linked(sw_net_items::ITEMS_CRATE, FRAME_PATH));

static INPUTS: [Port; 1] = [FRAMES];

/// The decoder, as the app and the worker link it. A layer that no frame has gets no lane.
pub static DECODER: DecoderKind = DecoderKind::linked(
    About::linked(
        (ID, "Network"),
        "The headers of each layer of captured frames, such as Ethernet, IP, TCP and UDP, their connections, and what is wrong.",
        (&INPUTS, sw_dissect::TRACKS),
    ),
    no_params,
    |params| {
        if params.is_empty() {
            Ok(Box::new(Packets::default()))
        } else {
            Err(BadParams("it takes none".into()))
        }
    },
)
.showing_found();

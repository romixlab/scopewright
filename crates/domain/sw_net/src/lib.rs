//! Network traffic (NET-1): the packets of a capture, read from its frames track.
//!
//! [packets] pages through them by a [Filter], [packet] gives one as a tree. Both dissect the stored frames again with
//! `sw_dissect`, so the tree is never stored and the filter knows every field the dissectors tell. The headers and the
//! connections, which the decoder writes on tracks of their own, are told as text by the describers this crate registers.

mod describe;
mod fields;
mod filter;
mod line;
mod panels;
mod places;
mod reads;
mod streams;
mod tree;

pub use fields::fields;
pub use filter::{Filter, FilterError};
pub use line::Line;
pub use panels::{Asked, Panels};
pub use places::{item_of, place_of, same_packet};
pub use reads::{Reply, SCAN_MAX, check, connection, openable, packet, packets};
pub use streams::{Headers, NoStreams, Stream, Streams, Walk, frames_of, is_connections, is_frames, passes};
pub use sw_net_api::PACKET_FILTER_MAX;
pub use tree::{Tree, cut, tree};

use sw_dissect::Input;
use sw_items::net::Frame;

/// The stored `frame` as the dissectors take it.
fn input<'f>(frame: &'f Frame<'_>) -> Input<'f> {
    Input {
        number: frame.number,
        link: frame.link,
        length: frame.length,
        data: frame.data.as_slice(),
    }
}

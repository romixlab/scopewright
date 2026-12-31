//! Dissectors of network packets, written from the standards (NET-3).
//!
//! [dissect] reads one frame layer by layer and tells a [Sink] what it finds: the fields of each layer with their place
//! in the frame, the header items a track stores, the packets of connections, what is wrong, and the data nobody reads. The
//! decoder that writes the layer tracks, the filter and the detail tree are three such listeners, so all three say
//! the same of a frame.
//!
//! A protocol is one module in `layers` behind one contract, [Dissector]. The README says how to add one.
//!
//! Damaged and cut frames are normal: a dissector reads through [Layer], which checks every length, and stops with what
//! is wrong; the fields told before stand.

#![no_std]

extern crate alloc;

mod checksum;
mod dissector;
mod field;
mod layer;
mod layers;
mod run;
mod sink;

pub use checksum::Checksum;
pub use dissector::{Claim, Dissector, Next};
pub use field::{Field, Value, ValueKind};
pub use layer::{Facts, Layer, Stop};
pub use layers::{CONNECTIONS, DISSECTORS, TRACKS, TROUBLES};
pub use run::{Input, LAYERS_MAX, dissect, of_claim};
pub use sink::{Place, Segment, Sink};

/// The fields of a frame itself, whatever it holds: they are read from the frame's item, no dissector tells them.
pub static FRAME_FIELDS: [&Field; 5] = [&FRAME_NUMBER, &FRAME_LENGTH, &FRAME_KEPT, &FRAME_INTERFACE_NAME, &FRAME_COMMENT];
/// The number of the frame in its capture, from 1.
pub static FRAME_NUMBER: Field = Field::new("frame.number", "Number", ValueKind::Number);
/// How long the frame was on the wire, in bytes.
pub static FRAME_LENGTH: Field = Field::new("frame.len", "Length", ValueKind::Number);
/// How many bytes of the frame the capture kept.
pub static FRAME_KEPT: Field = Field::new("frame.cap_len", "Captured length", ValueKind::Number);
/// The name of the interface the frame was captured on, where the capture says it.
pub static FRAME_INTERFACE_NAME: Field = Field::new("frame.interface_name", "Interface", ValueKind::Text);
/// What people noted on the frame, where they did.
pub static FRAME_COMMENT: Field = Field::new("frame.comment", "Comment", ValueKind::Text);

/// Every field a frame may have, in the order of the layers.
pub fn fields() -> impl Iterator<Item = &'static Field> {
    let layers = DISSECTORS.iter().flat_map(|dissector| dissector.fields);
    FRAME_FIELDS.iter().chain(layers).copied()
}

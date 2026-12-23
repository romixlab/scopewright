//! The Record panel (REC-1): every input with its live level, its own record button, its set-up and its trouble.
//!
//! [`RecordPanel`] reads the session's inputs and follows their levels through the command API behind its gate, as an
//! agent does; every click is an [`Ask`], sent the same way. A part of the panel is a module of its own that draws
//! from [`Drawn`](drawn::Drawn) and gives back what the person asked for.
//!
//! [`InputParts`] is what one kind of input adds: a sound card its gain, its knob and its driver. The product crate
//! hands the parts in, so this crate depends on no kind of input.

mod drawn;
mod empty;
mod follow;
mod header;
mod list;
mod meter;
mod model;
mod panel;
mod parts;
mod row;
mod setup;
mod tracks;
mod trouble;
mod verdict;
mod wide;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_settings as _;

pub use empty::NO_INPUT;
pub use header::{RECORD, STOP};
pub use model::{Ask, Key, Now};
pub use panel::{RECORD_TITLE, RecordPanel};
pub use parts::{Help, Input, InputParts, LevelControl, Trouble};
pub use wide::WIDE_FROM;

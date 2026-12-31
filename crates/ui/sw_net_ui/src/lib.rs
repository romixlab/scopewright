//! The Packets panel (NET-6): the packets of a capture by a filter, the selected one as a tree of its fields and as its
//! bytes.
//!
//! It is the widget kind [PACKETS_VIEW], opened on the frames track of a capture. Everything it shows it reads through the
//! commands of `net`, so an agent reads the same.

mod bytes;
mod complete;
mod fields;
mod filter;
mod lane;
mod link;
mod list;
mod model;
mod panel;
mod selected;
mod tree;
mod widget;

pub use widget::{PACKETS_VIEW, PacketsWidget};

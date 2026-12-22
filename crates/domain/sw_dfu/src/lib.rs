//! Firmware update: what a device says of its firmware, and the steps of an update, each with what it left behind.
//!
//! A Portwright takes no image over its API: it restarts into the bootloader of its chip, and the image goes over USB
//! DFU from the PC.

pub mod node;

pub use node::Firmware;

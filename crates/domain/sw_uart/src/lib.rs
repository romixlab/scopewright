//! UART ports: line settings, send, received bytes as chunks on a track.
//!
//! The model of the terminal (UART-1) and of the bytes on the timeline (UART-2), without egui:
//!
//! - [mod@send]: typed text or hex as the items of the port's `tx` sink;
//! - [mod@port]: the calls of `ww_uart::Uart` that drive a port, found by path in a device's API;
//! - [mod@line]: the line settings, each checked against what the port can do;
//! - [mod@screen]: what a terminal's screen is fed: the bytes, with the time before each line, or as hex;
//! - [mod@kept]: what this PC keeps of each port, such as the line settings that worked;
//! - [mod@timing]: when each byte of a received chunk arrived;
//! - [mod@chunks]: received chunks as spans on the port's `rx` track;
//! - [ChunkDescriber]: a received chunk told as text, for a person and an agent (AI-20).

pub mod chunks;
mod describe;
pub mod kept;
pub mod line;
pub mod port;
pub mod screen;
pub mod send;
pub mod timing;

pub use describe::{CHUNK_CLEAN, CHUNK_CRATE, CHUNK_ERRORS, CHUNK_PATH, ChunkDescriber};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_devices as _;
use sw_items as _;

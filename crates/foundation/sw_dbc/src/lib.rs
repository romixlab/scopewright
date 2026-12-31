//! DBC files: the messages and signals of a CAN bus as data (CAN-6).
//!
//! [parse] reads a file as far as it goes: a statement with a mistake becomes a [Problem] with its line, and the rest
//! is read. A [Message] says which signals a frame carries, a [Signal] turns its bits into a number.
//!
//! ```
//! let file = "BO_ 256 Engine: 8 ECU\n SG_ Speed : 0|16@1+ (0.25,0) [0|16000] \"rpm\" Dash\n";
//! let database = sw_dbc::parse(file.as_bytes());
//! assert!(database.problems.is_empty());
//! let engine = database.messages.values().next().unwrap();
//! let speed = &engine.signals[0];
//! let raw = speed.raw(&[0x10, 0x27, 0, 0, 0, 0, 0, 0]).unwrap();
//! assert_eq!(speed.value(raw), 2500.0);
//! ```

#![no_std]

extern crate alloc;

mod bits;
mod details;
mod identifier;
mod model;
mod problem;
mod read;
mod signal_line;
mod text;
mod token;
mod unit;

pub use bits::{ByteOrder, Layout, SignalBits};
pub use model::{Database, LABELS_MAX, Limits, MESSAGES_MAX, Message, Multiplex, NumberKind, RANGES_MAX, Selection, Signal, lane_name};
pub use problem::{Fault, LineNumber, Missing, PROBLEMS_MAX, Problem, SignalFault, Unmarked};
pub use read::{FILE_MAX, parse};
pub use unit::{CELSIUS, KnownUnit, known_unit};

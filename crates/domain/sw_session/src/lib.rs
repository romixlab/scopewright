//! Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file.
//!
//! Written so far: the session's [Tapes], with the bench tape that the first act on hardware opens when nothing
//! records (Q5), each tape's [WhoTrack] of acts and its [DeviceTrack]s, and the shared [View]. A tape is a run of the
//! session's eventfull store ([sw_capture::Captures]); its acts are spans there, a track per actor (AI-8). [Changes]
//! keeps what changed, for the session's change feed (AI-10). The I2C transactions the session made are spans of a
//! track per bus ([BusTracks], I2C-2). A saved project stores each tape as a user item (PLAT-8). A file opened into the
//! session, such as a sound file, is a tape of its own ([Tapes::begin_file], FILE-2).
//! Comments and markers are user items too, put and changed by the actors as entries of the project track ([Editor]).

mod buses;
mod changes;
mod file;
#[cfg(test)]
mod fixtures;
mod items;
mod record;
mod stored;
mod tape_error;
mod tapes;
mod view;
mod who;

pub use buses::{BUS_TRACKS_MAX, BusError, BusTracks};
pub use changes::{Changes, FOLDS_MAX, Position, Reading};
pub use file::FileRun;
pub use items::{Editor, ItemError, Placed, TakeBackError, ThreadError};
pub use record::DeviceTrack;
pub use tape_error::TapeError;
pub use tapes::{ActRef, TAPES_MAX, Tape, TapeKind, Tapes, TapesMoved};
pub use view::{Cursor, Mover, Pointer, View};
pub use who::{Doer, WHO_LANES_MAX, WhoError, WhoTrack};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode as _;
use sw_devices as _;
use sw_layouts as _;

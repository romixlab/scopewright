//! Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file.
//!
//! Written so far: the session's [Tapes], with the bench tape that the first act on hardware opens when nothing
//! records (Q5), and each tape's [WhoTrack] of acts.

mod tapes;
mod who;

pub use tapes::{ActRef, TAPES_MAX, Tape, TapeError, TapeKind, Tapes};
pub use who::{ACTS_MAX, WhoTrack};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_decode as _;
use sw_devices as _;
use sw_items as _;
use sw_layouts as _;
use sw_session_api as _;
use sw_view_api as _;

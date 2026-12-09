//! Errors several areas return.

use ww_api::prelude::*;

use crate::time::SessionSpan;

/// A reference that names nothing.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum LookupError {
    /// No session is open on this connection.
    NoSession,
    /// No such tape in the session.
    UnknownTape,
    /// No such track on the tape.
    UnknownTrack,
    /// No such item on the track.
    UnknownItem,
    /// No device role of that name.
    UnknownRole,
    /// No such source.
    UnknownSource,
    /// No such entry in the project.
    UnknownEntry,
}
ww_api::api_error!(LookupError);

/// A request beyond a limit.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum LimitError {
    /// More than {max} at once.
    TooMany {
        /// The most allowed.
        max: u32,
    },
    /// A time range wider than {max}.
    RangeTooWide {
        /// The widest allowed.
        max: SessionSpan,
    },
}
ww_api::api_error!(LimitError);

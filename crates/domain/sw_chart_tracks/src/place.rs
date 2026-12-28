//! Where the time of a chart lies on the session's.

use crate::words;
use core::time::Duration;
use sw_capture::{Tick, Ticks};

/// `origin` of the tracks' clock on the session's.
pub(crate) fn placed(origin: Tick, shift: Ticks) -> Tick {
    Tick(origin.0.saturating_add(shift.0))
}

/// The note of where the time 0 of a chart lies.
pub(crate) fn origin_note(origin: Tick) -> String {
    if origin.0 == 0 {
        return "0 s is the start of the session.".to_owned();
    }
    let sign = if origin.0 < 0 { "-" } else { "" };
    format!("0 s is {sign}{} of the session.", words::length(Duration::from_nanos(origin.0.unsigned_abs())))
}

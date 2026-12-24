//! What a script's decoder adds to its session (DEC-6): it counts with what other scripts and agents add (SCR-1), so a
//! decoder that makes far more than it reads ends, and the recording goes on.

use super::Decoded;
use crate::state::Session;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use sw_capture::{CaptureError, Captures};
use ww_si::Count;
use ww_si::units::Byte;

/// Counts what a decoder is about to write in what scripts may add to `session`, and in `added`; says why it is
/// refused.
pub(super) fn counting(
    session: Weak<Session>,
    added: Arc<AtomicU64>,
) -> impl FnMut(Count<Byte, u64>) -> Result<(), String> + Send + 'static {
    move |bytes| {
        // a decoder without its session is about to end
        let Some(session) = session.upgrade() else { return Ok(()) };
        session.tapes().count_added(bytes).map_err(|full| full.to_string())?;
        added.fetch_add(bytes.get(), Ordering::Relaxed);
        Ok(())
    }
}

/// Drops the run of what was made of `decoded`, and gives back what it counted if its bytes go too.
pub(super) fn drop_output(session: &Session, captures: &Captures, decoded: &Decoded) -> Result<(), CaptureError> {
    let Some(output) = decoded.output else { return Ok(()) };
    // the bytes of a saved run stay in its file
    let is_freed = captures.store().is_unsaved(output);
    captures.drop_run(output)?;
    if is_freed {
        session.tapes().uncount_added(Count::new(decoded.added.swap(0, Ordering::Relaxed)));
    }
    Ok(())
}

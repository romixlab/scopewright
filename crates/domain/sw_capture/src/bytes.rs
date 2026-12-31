//! A project file as bytes: what a browser page opens from a file the person picked, and gives back as a download
//! (PLAT-6).

use crate::{APP, CaptureError, Captures, kept_bound, kept_options};
use eventfull_core::Actor;
use eventfull_store::{Refused, Store, StoreError};
use std::io::Write;
use sw_session_clock::SessionClock;
use ww_si::Count;
use ww_si::units::Byte;

impl Captures {
    /// The project in `bytes`, a whole project file, kept in memory as [Self::kept] keeps a new one: it holds at most
    /// `bytes_max`, and `drops` its oldest pieces there or refuses more. The runs of earlier sessions are placed on
    /// `clock` ([Self::placement]).
    ///
    /// # Errors
    ///
    /// [CaptureError] for bytes that are no project, more of them than `bytes_max` ([CaptureError::above_memory]), a
    /// project that rests on another file, or a clock that cannot be made.
    pub fn from_bytes(
        bytes: &[u8],
        (bytes_max, drops): (Count<Byte, u64>, bool),
        session: u64,
        clock: SessionClock,
    ) -> Result<Self, CaptureError> {
        let actor = Actor { id: APP, session };
        let store = Store::from_file_bytes(bytes, kept_options(actor), kept_bound(bytes_max, drops))?;
        Ok(Self::on(store, actor, clock, None)?.keeping(bytes_max, drops))
    }

    /// Writes the bytes of a project file holding what the store of [Self::kept] or [Self::from_bytes] holds now to
    /// `to`; how many. The runs go on, and what they did not seal yet is not in the bytes.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] for a store of a file, a closed one, or when `to` refuses a write.
    pub fn write_bytes(&self, to: &mut dyn Write) -> Result<Count<Byte, u64>, CaptureError> {
        Ok(Count::new(self.store.write_file_bytes(to)?))
    }
}

impl CaptureError {
    /// The bytes of a project too large for the memory it may take ([Captures::from_bytes]); `None` for another error.
    pub fn above_memory(&self) -> Option<Count<Byte, u64>> {
        match self {
            Self::Store(StoreError::Refused(Refused::AboveMemoryBound { bytes, .. })) => Some(Count::new(*bytes)),
            _ => None,
        }
    }

    /// Whether the project rests on or refers to another project that was not found.
    pub fn misses_reference(&self) -> bool {
        matches!(self, Self::Store(StoreError::Reference(_)))
    }
}

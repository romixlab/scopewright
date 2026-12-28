//! What every command of `scripts.entries` stands on: the area itself, its answers and its errors.

use crate::host::TrackHost;
use std::sync::Arc;
use sw_script_api::{EntriesError, ScriptsError};
use sw_scripts::ScriptsArea;
use wire_weaver::call::{CallError, Error};

pub(crate) type Reply<T> = Result<T, CallError<EntriesError>>;

/// The `scripts.entries` commands, as the app `H` serves them.
pub struct EntriesArea<'a, H> {
    pub(crate) host: &'a Arc<H>,
}

impl<'a, H: TrackHost> EntriesArea<'a, H> {
    /// The commands on `host`.
    pub fn new(host: &'a Arc<H>) -> Self {
        Self { host }
    }

    pub(crate) fn scripts(&self) -> ScriptsArea<'a, H> {
        ScriptsArea::new(self.host)
    }
}

/// `error` of a command on scripts as the answer of one on entries.
pub(crate) fn of_script(error: CallError<ScriptsError>) -> CallError<EntriesError> {
    match error {
        CallError::Api(why) => CallError::Api(EntriesError::Script { why }),
        CallError::Common(error) => CallError::Common(error),
        error => Error::internal(error.to_string()).into(),
    }
}

//! Why a project file does not open as a store (PLAT-8): it is another file, a damaged project, or a project of a
//! newer build.

use crate::Commands;
use crate::marks;
#[cfg(not(target_arch = "wasm32"))]
use crate::process::Process;
use std::sync::atomic::Ordering;
use sw_capture::CaptureError;
use sw_capture::eventfull_store::{Refused, StoreError};
use sw_session_api::{NewerFormat, SessionError};
use wire_weaver::call::{CallError, Error};

impl Commands {
    /// Whether a person was refused a project of a newer build since the last call: the window then offers the newer
    /// release.
    pub fn take_newer_refused(&self) -> bool {
        self.process.newer_refused.swap(false, Ordering::AcqRel)
    }
}

#[cfg(feature = "test-support")]
impl Commands {
    /// As after a person's refused open of a project of a newer build, for a test of what the window offers.
    pub fn refuse_newer(&self) {
        self.process.newer_refused.store(true, Ordering::Release);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Process {
    /// Keeps that a caller of `kind` was refused a project of a newer build, where `error` says so; a person's alone,
    /// as an agent or a script is told in its answer.
    pub(crate) fn note_newer(&self, kind: sw_api_types::ActorKind, error: &CallError<SessionError>) {
        let is_newer = matches!(error, CallError::Api(SessionError::NewerProject { .. }));
        if kind == sw_api_types::ActorKind::Person && is_newer {
            self.newer_refused.store(true, Ordering::Release);
        }
    }
}

/// The answer to a project file that does not open as a store.
pub(crate) fn open_error(error: &CaptureError) -> CallError<SessionError> {
    marks::project_failed("opened", error);
    let CaptureError::Store(store) = error else {
        return Error::internal(error.to_string()).into();
    };
    CallError::Api(answer(store))
}

/// What a refusal of the store says of the file.
fn answer(error: &StoreError) -> SessionError {
    if let Some(format) = newer(error) {
        return SessionError::NewerProject { format };
    }
    match error {
        StoreError::Io { .. } => SessionError::Io,
        StoreError::Damaged(_)
        | StoreError::Block(_)
        | StoreError::Describe(_)
        | StoreError::Read(_)
        | StoreError::Encode(_)
        | StoreError::Codec(_)
        | StoreError::Refused(Refused::Hole { .. } | Refused::OtherLayout { .. }) => SessionError::DamagedProject,
        _ => SessionError::NotAProject,
    }
}

/// The format of a file that a newer build wrote: a wire or a tape format above the one this build reads. A file
/// that states an older one, or none, is no newer.
fn newer(error: &StoreError) -> Option<NewerFormat> {
    match error {
        StoreError::Refused(Refused::WireLine { file: Some(file), reads, .. }) if file > reads => Some(NewerFormat::Wire {
            line: file.line.0,
            revision: file.revision.0,
            reads_line: reads.line.0,
            reads_revision: reads.revision.0,
        }),
        StoreError::Refused(Refused::OtherFormat { version }) if *version > ww_tape::VERSION => {
            Some(NewerFormat::Tape { file: *version, reads: ww_tape::VERSION })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_project_is_neither_newer_nor_another_file() {
        let damaged = StoreError::Refused(Refused::Hole { offset: 512 });
        assert_eq!(answer(&damaged), SessionError::DamagedProject);
        let other = StoreError::Refused(Refused::NotAProject);
        assert_eq!(answer(&other), SessionError::NotAProject);
    }

    #[test]
    fn a_tape_format_above_this_builds_is_of_a_newer_build() {
        let version = ww_tape::VERSION + 1;
        let format = NewerFormat::Tape { file: version, reads: ww_tape::VERSION };
        let refused = StoreError::Refused(Refused::OtherFormat { version });
        assert_eq!(answer(&refused), SessionError::NewerProject { format });
    }
}

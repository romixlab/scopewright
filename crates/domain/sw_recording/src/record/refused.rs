//! Why a source did not open for a recording, as a person reads it: the words of the wire stay in the log.

use crate::observing::NotObserved;
use sw_api_types::SourceRefOwned;
use sw_capture_api::{RECORD_SOURCES_MAX, REFUSAL_WHY_MAX, RefusalOwned, RefusedSourceOwned};
use wire_weaver::call::{Error, ErrorKind};
use ww_api::prelude::MaxLen;

/// What is said of an answer that has no words for a person.
const ELSE: &str = "the device did not open it; the log has its answer";
/// What is said of a call the gate denied without a reason.
const DENIED: &str = "it is not allowed";

/// Why a device's stream did not open, which it answered with `error`.
pub(crate) fn refusal(error: &Error) -> RefusalOwned {
    match error.kind() {
        ErrorKind::Unimplemented => RefusalOwned::NotOnDevice,
        ErrorKind::Overloaded => RefusalOwned::Busy,
        ErrorKind::Unavailable | ErrorKind::DeadlineExceeded | ErrorKind::Cancelled => RefusalOwned::NoAnswer,
        ErrorKind::Common => error.common_call().map_or_else(|| other(ELSE), |common| other(&common.to_string())),
        ErrorKind::Denied => other(error.deny_reason().unwrap_or(DENIED)),
        _ if error.cause().is_some_and(|cause| cause.is::<NotObserved>()) => other(NotObserved::WHY),
        _ => other(ELSE),
    }
}

/// The sound card of `source` did not connect because of `error`.
pub(crate) fn not_connected(source: SourceRefOwned, error: &Error) -> RefusedSourceOwned {
    crate::marks::not_opened(source.role.0.as_str(), source.path.as_str(), error);
    RefusedSourceOwned { source, why: other(&error.to_string()) }
}

/// The refusal that says `why`.
pub(crate) fn other(why: &str) -> RefusalOwned {
    let why = MaxLen::new(sw_actors::clipped(why, REFUSAL_WHY_MAX)).expect("clipped to REFUSAL_WHY_MAX");
    RefusalOwned::Other { why }
}

/// The sources of one recording that did not open.
#[derive(Default)]
pub(crate) struct Refused(Vec<RefusedSourceOwned>);

impl Refused {
    pub(crate) fn add(&mut self, source: SourceRefOwned, why: RefusalOwned) {
        self.0.push(RefusedSourceOwned { source, why });
    }

    /// Whether `source` is one of them.
    pub(crate) fn has(&self, source: &SourceRefOwned) -> bool {
        self.0.iter().any(|refused| refused.source == *source)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The sources alone.
    pub(crate) fn sources(&self) -> Vec<SourceRefOwned> {
        self.0.iter().map(|refused| refused.source.clone()).collect()
    }

    /// The list as the command answers it.
    pub(crate) fn listed(self) -> MaxLen<Vec<RefusedSourceOwned>, RECORD_SOURCES_MAX> {
        MaxLen::new(self.0).expect("a recording asks for no more than RECORD_SOURCES_MAX sources")
    }
}

impl From<Vec<RefusedSourceOwned>> for Refused {
    fn from(refused: Vec<RefusedSourceOwned>) -> Self {
        Self(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_has_no_words_of_the_wire() {
        let wire = "Remote device returned Unimplemented at item site 2 (handler)";
        assert_eq!(refusal(&Error::unimplemented(wire)), RefusalOwned::NotOnDevice);
        assert_eq!(refusal(&Error::new(ErrorKind::Overloaded, wire)), RefusalOwned::Busy);
        for gone in [ErrorKind::Unavailable, ErrorKind::DeadlineExceeded, ErrorKind::Cancelled] {
            assert_eq!(refusal(&Error::new(gone, wire)), RefusalOwned::NoAnswer);
        }
        for kind in [ErrorKind::Internal, ErrorKind::BadIndex, ErrorKind::Denied, ErrorKind::Common] {
            let told = refusal(&Error::new(kind, wire)).to_string();
            assert!(!told.is_empty() && !told.contains("site"), "{kind:?}: {told}");
        }
    }

    #[test]
    fn a_long_reason_is_cut() {
        let RefusalOwned::Other { why } = other(&"é".repeat(REFUSAL_WHY_MAX)) else {
            panic!("another reason");
        };
        assert_eq!(why.len(), REFUSAL_WHY_MAX);
    }
}

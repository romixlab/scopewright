//! Which session records each device stream (PLAT-8): one session at a time. A second session that asks for a
//! stream another records is refused, naming the first.
//!
//! A session claims the streams of a recording before it opens them. The claim holds while the recording starts and
//! then for as long as the session records; a recording that stopped leaves a claim that the next claim drops.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{SessionId, SourceRefOwned};
use sw_session_api::SESSIONS_MAX;

/// The streams one session records.
struct Claim {
    session: SessionId,
    sources: Vec<SourceRefOwned>,
    /// The session's flag of a running recording.
    recording: Arc<AtomicBool>,
    /// The recording is still starting: the claim holds whatever the flag says.
    starting: bool,
}

impl Claim {
    fn holds(&self) -> bool {
        self.starting || self.recording.load(Ordering::Acquire)
    }
}

/// The streams the sessions record, a claim per session.
#[derive(Default)]
pub(crate) struct Recorders {
    claims: Vec<Claim>,
}

impl Recorders {
    /// Claims `wanted` for `session`, whose flag `recording` tells when it records. With `every`, the streams others
    /// record are left out and the rest claimed; without, one stream another records refuses them all. Answers the
    /// streams claimed, or the session that records a stream it could not have.
    pub(crate) fn claim(
        &mut self,
        session: SessionId,
        recording: &Arc<AtomicBool>,
        wanted: &[SourceRefOwned],
        every: bool,
    ) -> Result<Vec<SourceRefOwned>, SessionId> {
        self.claims.retain(|claim| claim.session != session && claim.holds());
        let taker = |source: &SourceRefOwned| self.claims.iter().find(|claim| claim.sources.contains(source)).map(|claim| claim.session);
        let mut free = Vec::with_capacity(wanted.len());
        let mut taken = None;
        for source in wanted {
            match taker(source) {
                Some(other) => taken = taken.or(Some(other)),
                None => free.push(source.clone()),
            }
        }
        if let Some(other) = taken
            && (!every || free.is_empty())
        {
            return Err(other);
        }
        debug_assert!(self.claims.len() < SESSIONS_MAX, "a claim per session");
        self.claims.push(Claim {
            session,
            sources: free.clone(),
            recording: Arc::clone(recording),
            starting: true,
        });
        Ok(free)
    }

    /// The recording of `session` started: its claim holds while it records.
    pub(crate) fn started(&mut self, session: SessionId) {
        for claim in self.claims.iter_mut().filter(|claim| claim.session == session) {
            claim.starting = false;
        }
    }

    /// The recording of `session` did not start: its claim goes.
    pub(crate) fn release(&mut self, session: SessionId) {
        self.claims.retain(|claim| claim.session != session);
    }
}

#[cfg(test)]
mod tests {
    use super::Recorders;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use sw_api_types::{RoleOwned, SessionId, SourceRefOwned};
    use ww_api::prelude::MaxLen;

    const A: SessionId = SessionId(1);
    const B: SessionId = SessionId(2);

    fn source(path: &str) -> SourceRefOwned {
        SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new(path.to_owned()).expect("short"),
        }
    }

    #[test]
    fn a_stream_another_session_records_is_refused_naming_it() {
        let mut recorders = Recorders::default();
        let (a, b) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let claimed = recorders.claim(A, &a, &[source("uart"), source("i2c")], false);
        assert_eq!(claimed, Ok(vec![source("uart"), source("i2c")]));
        assert_eq!(recorders.claim(B, &b, &[source("i2c")], false), Err(A), "held while A starts");
        a.store(true, Ordering::Release);
        recorders.started(A);
        assert_eq!(recorders.claim(B, &b, &[source("uart"), source("gpio")], false), Err(A));
        assert_eq!(
            recorders.claim(B, &b, &[source("uart"), source("gpio")], true),
            Ok(vec![source("gpio")]),
            "every: the rest"
        );
        recorders.release(B);
        assert_eq!(recorders.claim(B, &b, &[source("uart")], true), Err(A), "every, and all taken");
        a.store(false, Ordering::Release);
        assert_eq!(recorders.claim(B, &b, &[source("uart")], false), Ok(vec![source("uart")]), "A stopped");
    }

    #[test]
    fn a_recording_that_did_not_start_frees_its_streams() {
        let mut recorders = Recorders::default();
        let (a, b) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        recorders.claim(A, &a, &[source("uart")], false).expect("free");
        recorders.release(A);
        assert!(recorders.claim(B, &b, &[source("uart")], false).is_ok());
    }
}

//! Which session records each device stream (PLAT-8): one session at a time. A second session that asks for a
//! stream another records is refused, naming the first.
//!
//! A session claims the streams of a recording before it opens them, and again for the streams that join the
//! recording later. A claim holds while its streams start and then for as long as the session records; the streams
//! a session stops are let go at once, and a recording that stopped leaves claims that the next claim drops.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{RoleOwned, SessionId, SourceRefOwned};
use sw_devices::DeviceStream;
use sw_session_api::{SESSIONS_MAX, SOURCES_MAX};
use ww_api::prelude::MaxLen;

/// One claim of [Recorders]: to start it, or to let it go when its streams did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimId(u64);

/// Devices that a call takes from [Recorders]: to let them go once it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakingId(u64);

/// Devices that a call is taking: no other session claims a stream of them meanwhile.
struct Taking {
    id: TakingId,
    /// The session of the call, if it has one.
    session: Option<SessionId>,
    /// The roles of the devices; `None` for every one.
    roles: Option<Vec<String>>,
}

impl Taking {
    /// Whether it takes the device of `source`.
    fn has(&self, source: &SourceRefOwned) -> bool {
        self.roles.as_ref().is_none_or(|roles| roles.iter().any(|role| *role == *source.role.0))
    }
}

/// Some streams one session records.
struct Claim {
    id: ClaimId,
    session: SessionId,
    sources: Vec<SourceRefOwned>,
    /// The session's flag of a running recording.
    recording: Arc<AtomicBool>,
    /// The streams are still starting: the claim holds whatever the flag says.
    starting: bool,
}

impl Claim {
    fn holds(&self) -> bool {
        !self.sources.is_empty() && (self.starting || self.recording.load(Ordering::Acquire))
    }
}

/// The streams the sessions record, in claims.
#[derive(Default)]
pub struct Recorders {
    claims: Vec<Claim>,
    /// As many as calls that take a device run.
    takings: Vec<Taking>,
    next: u64,
}

impl Recorders {
    /// Claims `wanted` for `session`, whose flag `recording` tells when it records. A stream the session holds
    /// already is left out. With `every`, the streams others record are left out and the rest claimed; without, one
    /// stream another records refuses them all. Answers the claim and the streams claimed, or the session that
    /// records a stream it could not have.
    pub fn claim(
        &mut self,
        session: SessionId,
        recording: &Arc<AtomicBool>,
        wanted: &[SourceRefOwned],
        every: bool,
    ) -> Result<(ClaimId, Vec<SourceRefOwned>), SessionId> {
        self.claims.retain(Claim::holds);
        let holder = |source: &SourceRefOwned| {
            let claimed = self.claims.iter().find(|claim| claim.sources.contains(source)).map(|claim| claim.session);
            claimed.or_else(|| {
                self.takings
                    .iter()
                    .filter(|taking| taking.has(source))
                    .find_map(|taking| taking.session.filter(|of| *of != session))
            })
        };
        let mut free = Vec::with_capacity(wanted.len());
        let mut taken = None;
        for source in wanted {
            match holder(source) {
                Some(own) if own == session => {}
                Some(other) => taken = taken.or(Some(other)),
                None => free.push(source.clone()),
            }
        }
        if let Some(other) = taken
            && (!every || free.is_empty())
        {
            return Err(other);
        }
        debug_assert!(self.claims.len() < SESSIONS_MAX * SOURCES_MAX, "a claim holds at least one stream");
        let id = ClaimId(self.next_id());
        self.claims.push(Claim {
            id,
            session,
            sources: free.clone(),
            recording: Arc::clone(recording),
            starting: true,
        });
        Ok((id, free))
    }

    /// The number of the next claim or taking.
    const fn next_id(&mut self) -> u64 {
        let id = self.next;
        self.next = id.wrapping_add(1);
        id
    }

    /// Takes the devices under `roles`, or every one with `None`, for a call of `session` that cuts what others record of
    /// them, which it may for the roles of `seen`. Until [Self::taken] no other session claims a stream of them.
    ///
    /// # Errors
    ///
    /// The session that records one not in `seen`, or starts to.
    pub fn take(&mut self, session: Option<SessionId>, roles: Option<&[&str]>, seen: &[String]) -> Result<TakingId, SessionId> {
        let id = TakingId(self.next_id());
        let roles = roles.map(|roles| roles.iter().map(|role| (*role).to_owned()).collect());
        let taking = Taking { id, session, roles };
        let is_cut = |source: &SourceRefOwned| taking.has(source) && !seen.iter().any(|role| *role == *source.role.0);
        let mut others = self.claims.iter().filter(|claim| Some(claim.session) != session && claim.holds());
        if let Some(other) = others.find(|claim| claim.sources.iter().any(is_cut)) {
            return Err(other.session);
        }
        self.takings.push(taking);
        Ok(id)
    }

    /// The call of `taking` ended: its devices may be recorded again.
    pub fn taken(&mut self, taking: TakingId) {
        self.takings.retain(|held| held.id != taking);
    }

    /// The roles whose streams sessions other than `own` record or start to record.
    pub fn roles_of_others(&self, own: Option<SessionId>) -> impl Iterator<Item = &str> {
        let others = self.claims.iter().filter(move |claim| Some(claim.session) != own && claim.holds());
        others.flat_map(|claim| &claim.sources).map(|source| source.role.0.as_str())
    }

    /// The streams of `claim` started: the claim holds while its session records.
    pub fn started(&mut self, claim: ClaimId) {
        for claim in self.claims.iter_mut().filter(|held| held.id == claim) {
            claim.starting = false;
        }
    }

    /// Whether `claim` still holds `source`: its session did not stop it since, nor record it anew.
    pub fn holds(&self, claim: ClaimId, source: &SourceRefOwned) -> bool {
        self.claims.iter().any(|held| held.id == claim && held.sources.contains(source))
    }

    /// The streams of `claim` did not start: the claim goes.
    pub fn release(&mut self, claim: ClaimId) {
        self.claims.retain(|held| held.id != claim);
    }

    /// `session` stopped recording `sources`: others may claim them.
    pub fn let_go(&mut self, session: SessionId, sources: &[SourceRefOwned]) {
        for claim in self.claims.iter_mut().filter(|claim| claim.session == session) {
            claim.sources.retain(|source| !sources.contains(source));
        }
        self.claims.retain(|claim| !claim.sources.is_empty());
    }
}

/// The name of `stream` of the device under `role` on the wire.
///
/// # Panics
///
/// For a role or a path longer than the wire takes: a mounted role and a path sw_devices lists never are.
pub fn source_ref(role: &str, stream: &DeviceStream) -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("a mounted role is valid")),
        path: MaxLen::new(stream.name.clone()).expect("sw_devices lists no path longer than SOURCE_PATH_MAX"),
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
        let (first, claimed) = recorders.claim(A, &a, &[source("uart"), source("i2c")], false).expect("free");
        assert_eq!(claimed, vec![source("uart"), source("i2c")]);
        assert_eq!(recorders.claim(B, &b, &[source("i2c")], false), Err(A), "held while A starts");
        a.store(true, Ordering::Release);
        recorders.started(first);
        assert_eq!(recorders.claim(B, &b, &[source("uart"), source("gpio")], false), Err(A));
        let (rest, claimed) = recorders.claim(B, &b, &[source("uart"), source("gpio")], true).expect("every: the rest");
        assert_eq!(claimed, vec![source("gpio")]);
        recorders.release(rest);
        assert_eq!(recorders.claim(B, &b, &[source("uart")], true), Err(A), "every, and all taken");
        a.store(false, Ordering::Release);
        assert_eq!(
            recorders.claim(B, &b, &[source("uart")], false).map(|(_, claimed)| claimed),
            Ok(vec![source("uart")]),
            "A stopped"
        );
    }

    #[test]
    fn a_device_is_taken_only_from_a_recording_that_was_seen_and_recorded_by_no_other_meanwhile() {
        let mut recorders = Recorders::default();
        let (a, b) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (starting, _) = recorders.claim(A, &a, &[source("uart")], false).expect("free");
        assert_eq!(recorders.take(Some(B), Some(&["pw0"]), &[]), Err(A), "it starts");
        assert_eq!(recorders.take(Some(B), None, &[]), Err(A), "every device");
        recorders.take(Some(B), Some(&["pw1"]), &[]).expect("another device");
        let own = recorders.take(Some(A), Some(&["pw0"]), &[]).expect("its own recording");
        recorders.taken(own);
        assert_eq!(recorders.roles_of_others(Some(B)).collect::<Vec<_>>(), ["pw0"]);

        let taking = recorders.take(Some(B), Some(&["pw0"]), &["pw0".to_owned()]).expect("seen");
        recorders.release(starting);
        assert_eq!(recorders.claim(A, &a, &[source("uart")], false), Err(B), "B takes the device");
        assert!(recorders.claim(B, &b, &[source("i2c")], false).is_ok(), "B's own recording");
        recorders.taken(taking);
        assert!(recorders.claim(A, &a, &[source("uart")], false).is_ok(), "the call ended");
    }

    #[test]
    fn a_recording_that_did_not_start_frees_its_streams() {
        let mut recorders = Recorders::default();
        let (a, b) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (claim, _) = recorders.claim(A, &a, &[source("uart")], false).expect("free");
        recorders.release(claim);
        assert!(recorders.claim(B, &b, &[source("uart")], false).is_ok());
    }

    #[test]
    fn a_claim_holds_no_stream_its_session_stopped_and_records_anew() {
        let mut recorders = Recorders::default();
        let a = Arc::new(AtomicBool::new(true));
        let (first, _) = recorders.claim(A, &a, &[source("uart")], false).expect("free");
        assert!(recorders.holds(first, &source("uart")));

        recorders.let_go(A, &[source("uart")]);
        let (second, _) = recorders.claim(A, &a, &[source("uart")], false).expect("free again");

        assert!(!recorders.holds(first, &source("uart")), "that recording of it is over");
        assert!(recorders.holds(second, &source("uart")));
    }

    #[test]
    fn streams_join_and_leave_a_running_recording_one_by_one() {
        let mut recorders = Recorders::default();
        let (a, b) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false)));
        let (first, _) = recorders.claim(A, &a, &[source("uart")], false).expect("free");
        recorders.started(first);
        let (joined, claimed) = recorders.claim(A, &a, &[source("uart"), source("i2c")], false).expect("its own and a free one");
        assert_eq!(claimed, vec![source("i2c")], "the stream it records already is left out");
        recorders.release(joined);
        assert!(
            recorders.claim(B, &b, &[source("i2c")], false).is_ok(),
            "a join that did not start frees only its own"
        );
        assert_eq!(recorders.claim(B, &b, &[source("uart")], false), Err(A), "the first claim holds");
        recorders.let_go(A, &[source("uart")]);
        assert!(
            recorders.claim(B, &b, &[source("uart")], false).is_ok(),
            "a stream A stopped is free while A records on"
        );
    }
}

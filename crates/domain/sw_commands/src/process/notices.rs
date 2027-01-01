//! The notices of scripts and agents that no window showed yet (SCR-13): see [crate::notify].

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use sw_api_types::{ActorId, SessionId, SessionTime};
use sw_session_api::SessionError;
use sw_session_host::calls::too_many;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use ww_si::Nanos;

/// Most notices that wait for the app to show them; one more is refused.
const NOTICES_MAX: usize = 32;

/// The shortest time between two notices of one caller.
const NOTICE_EVERY: Nanos<i64> = Nanos::new(1_000_000_000);

/// A short notice of an actor for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeOf {
    /// Who says it.
    pub by: ActorId,
    /// The session it is about.
    pub session: SessionId,
    /// One line of plain text.
    pub text: String,
}

/// The notices of the process that no window showed yet.
#[derive(Debug, Default)]
pub(crate) struct Notices(Mutex<Kept>);

#[derive(Debug, Default)]
struct Kept {
    waiting: VecDeque<NoticeOf>,
    /// When each caller gave its last one, for [NOTICE_EVERY].
    last: HashMap<ActorId, SessionTime>,
}

impl Notices {
    /// Keeps `notice`, given at `now`.
    pub(crate) fn put(&self, notice: NoticeOf, now: SessionTime) -> Result<(), CallError<SessionError>> {
        let mut kept = locked(&self.0);
        kept.last.retain(|_, at| now.raw().saturating_sub(at.raw()) < NOTICE_EVERY.get());
        if kept.last.contains_key(&notice.by) {
            return Err(too_many(1));
        }
        if kept.waiting.len() >= NOTICES_MAX {
            return Err(too_many(NOTICES_MAX));
        }
        kept.last.insert(notice.by, now);
        kept.waiting.push_back(notice);
        Ok(())
    }

    pub(crate) fn take(&self) -> Vec<NoticeOf> {
        locked(&self.0).waiting.drain(..).collect()
    }
}

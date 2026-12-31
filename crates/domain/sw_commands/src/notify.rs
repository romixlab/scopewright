//! `session.notify`: short notices of the actors, which the app shows the person (SCR-13).

use crate::Commands;
use crate::process::Process;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, SessionId, SessionTime, is_hidden};
use sw_session_api::{ChangeKind, NOTICE_MAX, SessionError};
use sw_session_host::calls::{connection, invalid, too_many};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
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
    fn put(&self, notice: NoticeOf, now: SessionTime) -> Result<(), CallError<SessionError>> {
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

    fn take(&self) -> Vec<NoticeOf> {
        locked(&self.0).waiting.drain(..).collect()
    }
}

/// `text` as one line, without the characters that do something in place of showing.
fn line(text: &str) -> String {
    let shown: String = text.chars().filter(|c| !is_hidden(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Shows `text` to the person as said by the caller of `cx`: at most one a second from each caller.
pub(crate) fn notify(process: &Arc<Process>, cx: &CallContext, text: &MaxLen<String, NOTICE_MAX>) -> Result<(), CallError<SessionError>> {
    let session = process.session(cx)?;
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    tell(process, (me.id, session.id), text)
}

/// As [notify], said by the actor and about the session given.
pub(crate) fn tell(process: &Process, (by, session): (ActorId, SessionId), text: &str) -> Result<(), CallError<SessionError>> {
    let text = line(text);
    if text.is_empty() {
        return Err(invalid(0, "a notice says something"));
    }
    process.notices.put(NoticeOf { by, session, text }, process.clock.now())?;
    // wakes the windows, whichever project each shows
    process.note(ChangeKind::Scripts);
    Ok(())
}

impl Commands {
    /// The notices since the last call, oldest first; the app shows them as toasts.
    pub fn take_notices(&self) -> Vec<NoticeOf> {
        self.process.notices.take()
    }
}

#[cfg(test)]
mod tests {
    use super::line;

    #[test]
    fn a_notice_is_one_plain_line() {
        assert_eq!(line(" 3V3\n\tdipped\u{1b}[31m "), "3V3 dipped [31m");
        assert_eq!(line("a\u{202e}b\u{2028}c"), "abc");
        assert_eq!(line("\n\u{200b}"), "");
    }
}

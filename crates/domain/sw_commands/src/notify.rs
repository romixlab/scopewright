//! `session.notify`: short notices of the actors, which the app shows the person (SCR-13).

use crate::commands::Commands;
use crate::process::Process;
use crate::process::notices::NoticeOf;
use std::sync::Arc;
use sw_api_types::{ActorId, SessionId, is_hidden};
use sw_session_api::{ChangeKind, NOTICE_MAX, SessionError};
use sw_session_host::calls::{connection, invalid};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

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

//! A call that takes devices from their recording does so only where the gate saw that recording as it judged the call: one that
//! began since is not cut (PLAT-8, DEV-27). From the look to the end of the call no other session records those devices.

use crate::host::{RecordHost, RecordedSession as _};
use sw_api_types::SessionId;
use sw_session_host::lock::locked;
use sw_session_host::recorders::TakingId;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind};

/// Why a call that would cut a recording is refused, and what to do.
pub const BEGAN: &str = "a recording began since this call was judged, and the call would cut it: ask again";

/// A call that takes devices, with what the gate saw as it let it run.
pub struct Cut<'a, H: RecordHost> {
    process: &'a H,
    /// The session of the caller; its own recording is its own to cut.
    session: Option<SessionId>,
    /// The roles that other sessions recorded then; `None` for a call past no gate, which takes any.
    seen: Option<Vec<String>>,
}

impl<'a, H: RecordHost> Cut<'a, H> {
    /// The call at `path` of the caller of `cx`. It takes out what the gate left for the call, so a command begins with it.
    pub fn begun(process: &'a H, cx: &CallContext, path: &str) -> Self {
        let seen = process.saw_recorded(cx, path);
        let session = process.session_of(cx).ok().map(|session| session.id());
        Self { process, session, seen }
    }

    /// Takes the devices under `roles`, or every one with `None`, right before the call cuts them; until the answer is
    /// dropped no other session starts to record them.
    ///
    /// # Errors
    ///
    /// Another session records one that the gate did not see recorded.
    pub fn take(&self, roles: Option<&[&str]>) -> Result<Taken<'a, H>, Error> {
        let taking = match &self.seen {
            None => None,
            Some(seen) => {
                let taken = locked(self.process.recorders()).take(self.session, roles, seen);
                Some(taken.map_err(|_recorded| Error::new(ErrorKind::Denied, BEGAN.to_owned()))?)
            }
        };
        Ok(Taken { process: self.process, taking })
    }
}

/// The devices of a [Cut], which others record again once it is dropped.
#[must_use = "dropped, the devices are free to be recorded"]
pub struct Taken<'a, H: RecordHost> {
    process: &'a H,
    taking: Option<TakingId>,
}

impl<H: RecordHost> Drop for Taken<'_, H> {
    fn drop(&mut self) {
        if let Some(taking) = self.taking {
            locked(self.process.recorders()).taken(taking);
        }
    }
}

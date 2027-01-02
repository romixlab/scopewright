//! `share`: a saved project shown to another PC by a link, and the link of another PC opened (SHR-1, SHR-2).
//!
//! The app does the work through a [Sharer] it gives [Commands](crate::Commands::use_sharer); without one, as in a headless
//! session or the web build, `list` says so and every other command is refused. The gate gives every command of this area to
//! the person alone. Who looks where (SHR-3) is no command: see [crate::onlookers].
//!
//! A project looked at over a link opens in a session of its own that changes nothing. What such a project keeps to be started
//! at its opening, its scripts, recipes, settings and layout, is left alone: it came from another PC.

use crate::ports::share::NewShare;
use crate::ports::share::ShareReply;
use crate::ports::share::Sharer;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SessionId;
use sw_session_host::lock::locked;
use sw_share_api::{GuestId, JoinId, LinkLife, LinkTextOwned, NAME_MAX, ShareError, ShareId, ShareStateOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// Why a session without a sharer refuses the commands.
const NO_SHARER: &str = "this session shares nothing: it runs without the app's window, or in a browser";

/// The name of the opening of a shared project, run where it may wait for the other PC.
#[cfg(not(target_arch = "wasm32"))]
const SHOW_TASK: &str = "sw-share-show";

/// The `share` area, as [Commands](crate::Commands) serves it.
pub struct ShareArea<'a> {
    process: &'a Arc<Process>,
}

impl Process {
    /// Tells the sharer that the project of session `id` closed.
    pub(crate) fn unshare(&self, id: SessionId) {
        // taken out of the lock: the sharer may be slow to end its guests
        let sharer = locked(&self.sharer).clone();
        if let Some(sharer) = sharer {
            sharer.closed(id);
        }
    }
}

impl<'a> ShareArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The app's sharer, or why there is none.
    fn sharer(&self) -> ShareReply<Arc<dyn Sharer>> {
        locked(&self.process.sharer).clone().ok_or_else(|| Error::unavailable(NO_SHARER).into())
    }

    /// The saved project of the caller's session, as [Sharer::start] takes it.
    fn project(&self, cx: &CallContext, (life, kept): (LinkLife, bool)) -> ShareReply<NewShare> {
        let session = self.process.session(cx)?;
        let project = locked(&session.project);
        let project = project.as_ref().ok_or(CallError::Api(ShareError::NotSaved))?;
        if project.read_only() {
            return Err(CallError::Api(ShareError::NotYours));
        }
        let saved = project.saved().ok_or(CallError::Api(ShareError::NotSaved))?;
        Ok(NewShare {
            file: saved.file().to_owned(),
            title: saved.name.to_string(),
            session: session.id,
            life,
            kept,
        })
    }
}

impl crate::commands::Commands {
    /// Counts what changed in the links of this PC and those opened here, for a window that asks in every frame.
    pub fn shares_revision(&self) -> u64 {
        locked(&self.process.sharer).as_ref().map_or(0, |sharer| sharer.revision())
    }
}

/// What `list` answers without a sharer.
fn no_sharer() -> ShareStateOwned {
    ShareStateOwned {
        shares: MaxLen::new(Vec::new()).expect("empty fits"),
        joins: MaxLen::new(Vec::new()).expect("empty fits"),
        unavailable: Some(MaxLen::new(NO_SHARER.to_owned()).expect("the reason fits TEXT_MAX")),
    }
}

impl sw_share_api::Share for ShareArea<'_> {
    async fn list(&self, _cx: &CallContext) -> ShareReply<ShareStateOwned> {
        Ok(self.sharer().map_or_else(|_| no_sharer(), |sharer| sharer.list()))
    }

    async fn start(&self, cx: &CallContext, life: LinkLife, kept: bool) -> ShareReply<ShareId> {
        let sharer = self.sharer()?;
        let share = self.project(cx, (life, kept))?;
        let session = share.session;
        let started = sharer.start(share).await?;
        // the project may have closed while the link was made
        if !kept && self.process.with_sessions(|sessions| sessions.get(session).is_none()) {
            sharer.closed(session);
        }
        Ok(started)
    }

    async fn link(&self, _cx: &CallContext, share: ShareId) -> ShareReply<LinkTextOwned> {
        self.sharer()?.link(share)
    }

    async fn answer(&self, _cx: &CallContext, share: ShareId, guest: GuestId, yes: bool) -> ShareReply<()> {
        self.sharer()?.answer(share, guest, yes)
    }

    async fn end_guest(&self, _cx: &CallContext, share: ShareId, guest: GuestId) -> ShareReply<()> {
        self.sharer()?.end_guest(share, guest)
    }

    async fn set_together(&self, _cx: &CallContext, share: ShareId, on: bool) -> ShareReply<()> {
        self.sharer()?.set_together(share, on)
    }

    async fn end(&self, _cx: &CallContext, share: ShareId) -> ShareReply<()> {
        self.sharer()?.end(share)
    }

    async fn end_all(&self, _cx: &CallContext) -> ShareReply<()> {
        self.sharer()?.end_all();
        Ok(())
    }

    async fn join(&self, _cx: &CallContext, link: LinkTextOwned, name: MaxLen<String, NAME_MAX>) -> ShareReply<JoinId> {
        self.sharer()?.join(&link, &name)
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn show(&self, cx: &CallContext, join: JoinId) -> ShareReply<SessionId> {
        let sharer = self.sharer()?;
        let shown = sharer.shown(join)?;
        let (process, cx) = (Arc::clone(self.process), *cx);
        let tasks = Arc::clone(&process.tasks);
        let open = move || crate::opening::open_shared(&process, &cx, shown);
        let session = sw_session_host::host::blocking(&*tasks, SHOW_TASK, open).await?.map_err(not_opened)?;
        if !sharer.opened(join, session) {
            // left while it opened: nothing feeds the session any more
            crate::opening::end_shared(self.process, session).await.map_err(not_opened)?;
            return Err(CallError::Api(ShareError::NoSuchLink));
        }
        Ok(session)
    }

    #[cfg(target_arch = "wasm32")]
    async fn show(&self, _cx: &CallContext, join: JoinId) -> ShareReply<SessionId> {
        match self.sharer()?.shown(join)? {}
    }

    async fn leave(&self, _cx: &CallContext, join: JoinId) -> ShareReply<()> {
        let shown_in = self.sharer()?.leave(join)?;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(session) = shown_in {
            crate::opening::end_shared(self.process, session).await.map_err(not_opened)?;
        }
        #[cfg(target_arch = "wasm32")]
        let _ = shown_in;
        Ok(())
    }
}

/// The answer to a shared project that did not open or close as a session.
#[cfg(not(target_arch = "wasm32"))]
fn not_opened(error: CallError<sw_session_api::SessionError>) -> CallError<ShareError> {
    match error {
        CallError::Api(why) => Error::unavailable(format!("the project of the other PC did not open: {why}")).into(),
        other => Error::internal(other.to_string()).into(),
    }
}

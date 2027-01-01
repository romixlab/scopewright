//! `updates`: which release of the app runs, the update check, download, pause, switch and restart
//! (PLAT-48).
//!
//! The app does the work through an [Updater] it gives [Commands](crate::Commands::use_updater); without one, as in a
//! headless session or the web build, every command but `status` is refused, saying why. A restart while a capture
//! of any open session records is refused unless the caller says `anyway`.

use crate::ports::updates::Updater;
use crate::ports::updates::UpdatesReply;
use crate::process::Process;
use std::sync::Arc;
use sw_session_host::lock::locked;
use sw_updates_api::{CheckStateOwned, RELEASE_ID_MAX, UpdatesError, UpdatesStatusOwned};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// Why a session without an updater refuses the commands.
const NO_UPDATER: &str = "this session updates no app: it runs without a window";

/// The `updates` area, as [Commands](crate::Commands) serves it.
pub struct UpdatesArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> UpdatesArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The app's updater, or why there is none.
    fn updater(&self) -> UpdatesReply<Arc<dyn Updater>> {
        locked(&self.process.updater).clone().ok_or_else(|| Error::unavailable(NO_UPDATER).into())
    }
}

/// What `status` answers without an updater: nothing installed, nothing to check.
fn no_updater() -> UpdatesStatusOwned {
    UpdatesStatusOwned {
        running: MaxLen::new(String::new()).expect("empty fits"),
        installed: None,
        restart_offered: false,
        releases: MaxLen::new(Vec::new()).expect("empty fits"),
        state: CheckStateOwned::Idle,
        check_refused: Some(MaxLen::new(NO_UPDATER.to_owned()).expect("the reason fits TEXT_MAX")),
        newest_seen: None,
        newest: None,
        held: None,
    }
}

impl sw_updates_api::Updates for UpdatesArea<'_> {
    async fn status(&self, _cx: &CallContext) -> UpdatesReply<UpdatesStatusOwned> {
        Ok(self.updater().map_or_else(|_| no_updater(), |updater| updater.status()))
    }

    async fn check(&self, _cx: &CallContext) -> UpdatesReply<()> {
        self.updater()?.check()
    }

    async fn download(&self, _cx: &CallContext) -> UpdatesReply<()> {
        self.updater()?.download()
    }

    async fn pause(&self, _cx: &CallContext) -> UpdatesReply<()> {
        self.updater()?.pause()
    }

    async fn resume(&self, _cx: &CallContext) -> UpdatesReply<()> {
        self.updater()?.resume()
    }

    async fn switch(&self, _cx: &CallContext, release: MaxLen<String, RELEASE_ID_MAX>) -> UpdatesReply<()> {
        self.updater()?.switch(&release)
    }

    async fn follow(&self, _cx: &CallContext) -> UpdatesReply<()> {
        self.updater()?.follow()
    }

    async fn restart(&self, _cx: &CallContext, anyway: bool) -> UpdatesReply<()> {
        let updater = self.updater()?;
        if self.process.records() && !anyway {
            return Err(CallError::Api(UpdatesError::Recording));
        }
        updater.restart()
    }
}

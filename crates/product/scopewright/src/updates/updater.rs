//! The `updates` commands over the badge's update source (PLAT-48): what `sw_commands` calls for a person, the
//! palette or an agent.

use std::sync::Arc;

use sw_api::sw_updates_api::{
    CheckStateOwned, KeptReleaseOwned, LABEL_MAX, RELEASE_ID_MAX, RELEASES_MAX, TEXT_MAX, UpdatesError, UpdatesStatusOwned, VERSION_MAX,
};
use sw_commands::{Updater, UpdatesReply};
use ve_update::{Relaunch, Release, Running, UpdateState, View};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

use super::UpdateSource;

/// Why a check is refused while one runs.
const CHECK_RUNS: &str = "a check or download runs already: its state shows in the status";

/// The app's updater as the `updates` area sees it: the bar's source, and the restart the bar plans too.
pub(crate) struct AppUpdater {
    pub(crate) source: Arc<dyn UpdateSource>,
    pub(crate) relaunch: Relaunch,
    /// The main window, which a restart closes.
    pub(crate) ctx: egui::Context,
}

/// A refusal with `why`.
fn refused(why: impl Into<String>) -> CallError<UpdatesError> {
    Error::unavailable(why.into()).into()
}

impl Updater for AppUpdater {
    fn status(&self) -> UpdatesStatusOwned {
        status_of(&self.source.view())
    }

    fn check(&self) -> UpdatesReply<()> {
        let view = self.source.view();
        let Some(updates) = &view.updates else {
            return Err(refused(not_managed(&view)));
        };
        updates.check.clone().map_err(refused)?;
        if updates.busy() {
            return Err(refused(CHECK_RUNS));
        }
        self.source.check();
        Ok(())
    }

    fn download(&self) -> UpdatesReply<()> {
        let view = self.source.view();
        match view.updates.as_ref().map(|u| &u.state) {
            Some(UpdateState::Available { .. }) => {
                self.source.download();
                Ok(())
            }
            _ => Err(CallError::Api(UpdatesError::NothingToDownload)),
        }
    }

    fn switch(&self, release: &str) -> UpdatesReply<()> {
        let view = self.source.view();
        let kept = view.release(release).ok_or(CallError::Api(UpdatesError::UnknownRelease))?;
        kept.switch.clone().map_err(refused)?;
        self.source.switch(release);
        Ok(())
    }

    fn restart(&self) -> UpdatesReply<()> {
        let view = self.source.view();
        if view.newer().is_none() {
            return Err(CallError::Api(UpdatesError::NothingNewer));
        }
        if let Some(working) = &view.working {
            return Err(refused(format!("not now: {working}")));
        }
        let program = self.source.program().map_err(refused)?;
        self.relaunch.request(&self.ctx, program);
        Ok(())
    }
}

/// Why a build without updates checks nothing: what it is, in the updater's words.
fn not_managed(view: &View) -> String {
    match &view.running {
        Running::Other(what) => what.clone(),
        Running::Release(_) => "the updater has not read the install yet".to_owned(),
    }
}

/// `text`, cut at a character boundary to at most `N` bytes.
fn clip<const N: usize>(text: &str) -> MaxLen<String, N> {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|end| *end <= N).last().unwrap_or(0);
    MaxLen::new(text[..end].to_owned()).expect("cut to N bytes")
}

/// The status the commands answer from the bar's `view`.
pub(crate) fn status_of(view: &View) -> UpdatesStatusOwned {
    let running = match &view.running {
        Running::Release(id) => view.release(id).map_or_else(|| id.clone(), Release::label),
        Running::Other(what) => what.clone(),
    };
    let releases = view.releases.iter().take(RELEASES_MAX).map(|r| kept(view, r)).collect();
    let updates = view.updates.as_ref();
    UpdatesStatusOwned {
        running: clip::<LABEL_MAX>(&running),
        installed: view.installed.as_deref().map(clip::<RELEASE_ID_MAX>),
        restart_offered: view.newer().is_some(),
        releases: MaxLen::new(releases).expect("at most RELEASES_MAX"),
        state: updates.map_or(CheckStateOwned::Idle, |u| state_of(&u.state)),
        check_refused: match updates {
            Some(u) => u.check.as_ref().err().map(|why| clip::<TEXT_MAX>(why)),
            None => Some(clip::<TEXT_MAX>(&not_managed(view))),
        },
        newest_seen: updates.and_then(|u| u.newest_seen.as_deref()).map(clip::<VERSION_MAX>),
    }
}

/// A kept release as the status lists it.
fn kept(view: &View, release: &Release) -> KeptReleaseOwned {
    KeptReleaseOwned {
        id: clip::<RELEASE_ID_MAX>(&release.id),
        version: clip::<VERSION_MAX>(&release.version),
        runs: view.running == Running::Release(release.id.clone()),
        installed: view.installed.as_deref() == Some(release.id.as_str()),
        note: release.note.as_deref().map(clip::<TEXT_MAX>),
        switch_refused: release.switch.as_ref().err().map(|why| clip::<TEXT_MAX>(why)),
    }
}

/// The check's state as the status gives it.
fn state_of(state: &UpdateState) -> CheckStateOwned {
    match state {
        UpdateState::Idle => CheckStateOwned::Idle,
        UpdateState::Checking { .. } => CheckStateOwned::Checking,
        UpdateState::UpToDate { .. } => CheckStateOwned::UpToDate,
        UpdateState::Available { version, size } => {
            CheckStateOwned::Available { version: clip::<VERSION_MAX>(version), size: Bytes::new(*size) }
        }
        UpdateState::Downloading { version, done, total } => CheckStateOwned::Downloading {
            version: clip::<VERSION_MAX>(version),
            done: Bytes::new(*done),
            total: Bytes::new(*total),
        },
        UpdateState::Verifying { version } => CheckStateOwned::Verifying { version: clip::<VERSION_MAX>(version) },
        UpdateState::Failed { reason } => CheckStateOwned::Failed { reason: clip::<TEXT_MAX>(reason) },
    }
}

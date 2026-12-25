//! The `updates` commands over the badge's update source (PLAT-48): what `sw_commands` calls for a person, the
//! palette or an agent.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sw_api::sw_updates_api::{
    CheckStateOwned, DownloadLineOwned, DownloadSpeed, FateOwned, KeptReleaseOwned, LABEL_MAX, NewestReleaseOwned, RELEASE_ID_MAX,
    RELEASES_MAX, TEXT_MAX, UpdatesError, UpdatesStatusOwned, VERSION_MAX,
};
use sw_commands::{Updater, UpdatesReply};
use ve_update::{Fate, Line, Newest, Relaunch, Release, Releases, Running, UpdateState, Updates, View};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Secs};

use super::UpdateSource;

/// Why a check is refused while one runs.
const CHECK_RUNS: &str = "a check or download runs already: its state shows in the status";

/// The app's updater as the `updates` area sees it: the bar's source, and the restart the bar plans too.
pub(crate) struct AppUpdater {
    pub(crate) source: Arc<dyn UpdateSource>,
    pub(crate) relaunch: Relaunch,
    /// The main window, which a restart closes.
    pub(crate) ctx: egui::Context,
    /// The clock waits count from, in seconds since 1970; the system's when `None`.
    pub(crate) now_unix: Option<i64>,
}

impl AppUpdater {
    /// The time now, in seconds since 1970.
    fn now(&self) -> i64 {
        self.now_unix.unwrap_or_else(|| {
            let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
    }

    /// Whether the update check's state is one that `holds`.
    fn state_is(&self, holds: impl Fn(&UpdateState) -> bool) -> bool {
        self.source.view().updates.as_ref().is_some_and(|u| holds(&u.state))
    }
}

/// A refusal with `why`.
fn refused(why: impl Into<String>) -> CallError<UpdatesError> {
    Error::unavailable(why.into()).into()
}

impl Updater for AppUpdater {
    fn status(&self) -> UpdatesStatusOwned {
        status_of(&self.source.view(), self.now())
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
        let Some(updates) = view.updates.as_ref().filter(|u| downloads(u)) else {
            return Err(CallError::Api(UpdatesError::NothingToDownload));
        };
        updates.check.clone().map_err(refused)?;
        self.source.download();
        Ok(())
    }

    fn pause(&self) -> UpdatesReply<()> {
        if !self.state_is(|s| matches!(s, UpdateState::Downloading { .. })) {
            return Err(CallError::Api(UpdatesError::NothingToPause));
        }
        self.source.pause();
        Ok(())
    }

    fn resume(&self) -> UpdatesReply<()> {
        if !self.state_is(|s| matches!(s, UpdateState::Paused { .. })) {
            return Err(CallError::Api(UpdatesError::NothingPaused));
        }
        self.download()
    }

    fn follow(&self) -> UpdatesReply<()> {
        if self.source.view().updates.as_ref().is_none_or(|u| u.held.is_none()) {
            return Err(CallError::Api(UpdatesError::NothingHeld));
        }
        Releases::follow(&*self.source);
        Ok(())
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

/// Whether a download may start or go on now: one that is paused or broke off, or the newest release, which waits.
fn downloads(updates: &Updates) -> bool {
    match &updates.state {
        UpdateState::Available { .. } | UpdateState::Paused { .. } => true,
        UpdateState::Downloading { line, .. } => matches!(line, Line::Retrying { .. }),
        UpdateState::Checking { .. } | UpdateState::Verifying { .. } => false,
        UpdateState::Idle | UpdateState::UpToDate { .. } | UpdateState::Failed { .. } => {
            matches!(&updates.newest, Some(Newest { fate: Fate::DownloadsAt(_) | Fate::Waits, .. }))
        }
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

/// The seconds from `from` to `to`, 0 where `to` is past.
fn span(from: i64, to: i64) -> Secs<u32> {
    Secs::new(u32::try_from(to.saturating_sub(from).max(0)).unwrap_or(u32::MAX))
}

/// The status the commands answer from the bar's `view` at `now`, in seconds since 1970.
fn status_of(view: &View, now: i64) -> UpdatesStatusOwned {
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
        state: updates.map_or(CheckStateOwned::Idle, |u| state_of(&u.state, now)),
        check_refused: match updates {
            Some(u) => u.check.as_ref().err().map(|why| clip::<TEXT_MAX>(why)),
            None => Some(clip::<TEXT_MAX>(&not_managed(view))),
        },
        newest_seen: updates.and_then(|u| u.newest_seen.as_deref()).map(clip::<VERSION_MAX>),
        newest: updates.and_then(|u| u.newest.as_ref()).map(|n| newest(n, now)),
        held: updates.and_then(|u| u.held.as_deref()).map(clip::<RELEASE_ID_MAX>),
    }
}

/// The newest release as the status gives it at `now`.
fn newest(newest: &Newest, now: i64) -> NewestReleaseOwned {
    NewestReleaseOwned {
        version: clip::<VERSION_MAX>(&newest.version),
        fate: match &newest.fate {
            Fate::DownloadsAt(at) => FateOwned::Downloads { due_in: span(now, *at) },
            Fate::Waits => FateOwned::Waits,
            Fate::Ready(id) => FateOwned::Ready { id: clip::<RELEASE_ID_MAX>(id) },
            Fate::FailedTrial => FateOwned::FailedTrial,
        },
    }
}

/// How a download arrives, as the status gives it at `now`.
fn line_of(line: &Line, now: i64) -> DownloadLineOwned {
    match line {
        Line::Starting => DownloadLineOwned::Starting,
        Line::Moving { bytes_per_s, left_s } => DownloadLineOwned::Moving {
            speed: DownloadSpeed::new(*bytes_per_s),
            left: Secs::new(u32::try_from(*left_s).unwrap_or(u32::MAX)),
        },
        Line::Stalled(since) => DownloadLineOwned::Stalled { quiet: span(*since, now) },
        Line::Retrying { at_unix, reason } => DownloadLineOwned::Retrying { due_in: span(now, *at_unix), reason: clip::<TEXT_MAX>(reason) },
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

/// The check's state as the status gives it at `now`.
fn state_of(state: &UpdateState, now: i64) -> CheckStateOwned {
    match state {
        UpdateState::Idle => CheckStateOwned::Idle,
        UpdateState::Checking { .. } => CheckStateOwned::Checking,
        UpdateState::UpToDate { .. } => CheckStateOwned::UpToDate,
        UpdateState::Available { version, size } => {
            CheckStateOwned::Available { version: clip::<VERSION_MAX>(version), size: Bytes::new(*size) }
        }
        UpdateState::Downloading { version, done, total, line } => CheckStateOwned::Downloading {
            version: clip::<VERSION_MAX>(version),
            done: Bytes::new(*done),
            total: Bytes::new(*total),
            line: line_of(line, now),
        },
        UpdateState::Paused { version, done, total } => CheckStateOwned::Paused {
            version: clip::<VERSION_MAX>(version),
            done: Bytes::new(*done),
            total: Bytes::new(*total),
        },
        UpdateState::Verifying { version } => CheckStateOwned::Verifying { version: clip::<VERSION_MAX>(version) },
        UpdateState::Failed { reason } => CheckStateOwned::Failed { reason: clip::<TEXT_MAX>(reason) },
    }
}

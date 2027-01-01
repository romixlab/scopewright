//! An updater that answers as a kept release would and counts the calls that act, for tests of the `updates` area.

use crate::ports::updates::{Updater, UpdatesReply};
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_updates_api::{CheckStateOwned, UpdatesError, UpdatesStatusOwned};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// An updater whose status offers a restart; check, pause, follow and restart succeed and are counted, download,
/// resume and switch are refused.
#[derive(Debug, Default)]
pub struct CountingUpdater {
    checks: AtomicUsize,
    pauses: AtomicUsize,
    follows: AtomicUsize,
    restarts: AtomicUsize,
}

impl CountingUpdater {
    /// How many checks it started.
    pub fn checks(&self) -> usize {
        self.checks.load(Ordering::Relaxed)
    }

    /// How many pauses it took.
    pub fn pauses(&self) -> usize {
        self.pauses.load(Ordering::Relaxed)
    }

    /// How many times it followed updates again.
    pub fn follows(&self) -> usize {
        self.follows.load(Ordering::Relaxed)
    }

    /// How many restarts it did.
    pub fn restarts(&self) -> usize {
        self.restarts.load(Ordering::Relaxed)
    }
}

impl Updater for CountingUpdater {
    fn status(&self) -> UpdatesStatusOwned {
        UpdatesStatusOwned {
            running: MaxLen::new("0.1.0".to_owned()).expect("short"),
            installed: Some(MaxLen::new("0.2.0-0000000".to_owned()).expect("short")),
            restart_offered: true,
            releases: MaxLen::default(),
            state: CheckStateOwned::UpToDate,
            check_refused: None,
            newest_seen: None,
            newest: None,
            held: None,
        }
    }

    fn check(&self) -> UpdatesReply<()> {
        self.checks.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn download(&self) -> UpdatesReply<()> {
        Err(CallError::Api(UpdatesError::NothingToDownload))
    }

    fn pause(&self) -> UpdatesReply<()> {
        self.pauses.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn resume(&self) -> UpdatesReply<()> {
        Err(CallError::Api(UpdatesError::NothingPaused))
    }

    fn follow(&self) -> UpdatesReply<()> {
        self.follows.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn switch(&self, _release: &str) -> UpdatesReply<()> {
        Err(CallError::Api(UpdatesError::UnknownRelease))
    }

    fn restart(&self) -> UpdatesReply<()> {
        self.restarts.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

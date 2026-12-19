//! `updates` through the gate: refused without the app's updater, and a restart refused while a capture records
//! unless the caller says `anyway` (PLAT-48).

use crate::Bench;
use crate::record::{of_pw0, record};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_api::Scopewright as _;
use sw_commands::{Updater, UpdatesReply};
use sw_updates_api::{CheckStateOwned, Updates as _, UpdatesError, UpdatesStatusOwned};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// An updater that counts its restarts and refuses nothing.
#[derive(Default)]
struct Counting {
    restarts: AtomicUsize,
}

impl Updater for Counting {
    fn status(&self) -> UpdatesStatusOwned {
        UpdatesStatusOwned {
            running: MaxLen::new("0.1.0".to_owned()).expect("short"),
            installed: None,
            restart_offered: true,
            releases: MaxLen::default(),
            state: CheckStateOwned::UpToDate,
            check_refused: None,
            newest_seen: None,
        }
    }

    fn check(&self) -> UpdatesReply<()> {
        Ok(())
    }

    fn download(&self) -> UpdatesReply<()> {
        Err(CallError::Api(UpdatesError::NothingToDownload))
    }

    fn switch(&self, _release: &str) -> UpdatesReply<()> {
        Err(CallError::Api(UpdatesError::UnknownRelease))
    }

    fn restart(&self) -> UpdatesReply<()> {
        self.restarts.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn without_an_updater_only_the_status_answers() {
    let bench = Bench::new();
    let updates = bench.served.updates();
    let status = updates.status(&Bench::person()).await.expect("always readable");
    assert!(status.check_refused.is_some(), "it says why a check cannot run");
    let check = updates.check(&Bench::person()).await;
    assert!(matches!(check, Err(CallError::Unavailable(_))), "{check:?}");
    let restart = updates.restart(&Bench::person(), true).await;
    assert!(matches!(restart, Err(CallError::Unavailable(_))), "{restart:?}");
}

#[tokio::test(start_paused = true)]
async fn a_restart_waits_for_anyway_while_a_capture_records() {
    let bench = Bench::new();
    let updater = Arc::new(Counting::default());
    bench.commands.use_updater(updater.clone());
    let updates = bench.served.updates();
    assert_eq!(updates.status(&Bench::person()).await.expect("readable"), updater.status(), "the app's answer");

    record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let refused = updates.restart(&Bench::person(), false).await;
    assert!(matches!(refused, Err(CallError::Api(UpdatesError::Recording))), "{refused:?}");
    assert_eq!(updater.restarts.load(Ordering::Relaxed), 0, "nothing restarted");
    updates.restart(&Bench::person(), true).await.expect("anyway");
    assert_eq!(updater.restarts.load(Ordering::Relaxed), 1);
}

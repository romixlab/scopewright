//! The thread that sends: it connects, empties the queue, and connects again when the app comes back.

use crate::OpenError;
use crate::link::{Link, Sent};
use crate::queue::{Next, Queue};
use core::time::Duration;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use sw_client::Options;
use tokio::time::{sleep, timeout};
use ww_si::Millis;

/// How long values gather before they go: a loop at 1 kHz makes 50 calls a second, not 1,000.
const GATHER: Millis<u32> = Millis::new(20);
/// How long a busy app is left alone.
const BUSY_WAIT: Millis<u32> = Millis::new(50);
/// How often a program looks whether the app is there again.
const LOOK_EVERY: Millis<u32> = Millis::new(500);
/// How long the goodbye may take: the app ends the tracks of a program that just goes, too.
const GOODBYE_WAIT_MAX: Millis<u32> = Millis::new(1_000);
/// What the tracks and the program are told while there is no app.
const AWAY: &str = "Scopewright was closed";

/// How the work on a connection ended.
enum Ended {
    /// The program is done.
    Closing,
    /// The app is gone.
    Lost,
}

/// Connects as `options` say, tells `opened` how that went, and sends what comes into `queue` until its end.
pub(crate) fn work(queue: &Arc<Queue>, options: &Options, opened: &SyncSender<Result<(), OpenError>>) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            // nobody waits for the answer any more: there is nothing to tell
            let _told = opened.send(Err(OpenError::Thread(error)));
            return;
        }
    };
    runtime.block_on(async {
        match Link::open(options, queue.clock()).await {
            Ok(link) => {
                if opened.send(Ok(())).is_ok() {
                    go_on(queue, options, link).await;
                }
            }
            Err(error) => {
                let _told = opened.send(Err(error));
            }
        }
    });
    queue.end();
}

/// Sends over `link`, and over the next one when the app comes back, until the program is done.
async fn go_on(queue: &Queue, options: &Options, mut link: Link) {
    loop {
        match serve(queue, &mut link).await {
            Ended::Closing => {
                let _late = timeout(Duration::from(GOODBYE_WAIT_MAX), link.close()).await;
                return;
            }
            Ended::Lost => queue.away(AWAY),
        }
        let Some(next) = again(queue, options).await else { return };
        link = next;
        queue.back(link.zero());
    }
}

/// Empties `queue` over `link`.
async fn serve(queue: &Queue, link: &mut Link) -> Ended {
    loop {
        match queue.next() {
            Next::End => return Ended::Closing,
            Next::Wait => {
                tokio::select! {
                    () = queue.woken() => {}
                    () = link.gone() => return Ended::Lost,
                }
                if !queue.is_closing() {
                    sleep(Duration::from(GATHER)).await;
                }
            }
            Next::Send(loads) => {
                let sent = tokio::select! {
                    sent = link.send(queue, loads) => sent,
                    () = queue.ended() => return Ended::Closing,
                };
                queue.sent();
                match sent {
                    Sent::All => {}
                    Sent::Busy => sleep(Duration::from(BUSY_WAIT)).await,
                    Sent::Lost => return Ended::Lost,
                }
            }
        }
    }
}

/// Looks for the app until it is there; `None` when the program ends first.
async fn again(queue: &Queue, options: &Options) -> Option<Link> {
    loop {
        if queue.gives_up() {
            return None;
        }
        // an app that does not fit any more may be updated or closed again: every reason is worth another look
        tokio::select! {
            link = Link::open(options, queue.clock()) => if let Ok(link) = link {
                return Some(link);
            },
            () = queue.ended() => return None,
        }
        tokio::select! {
            () = queue.woken() => {}
            () = sleep(Duration::from(LOOK_EVERY)) => {}
        }
    }
}

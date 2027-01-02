//! The recordings that wait for their device (REC-19).

use crate::state::lanes::Lanes;
use futures_channel::{mpsc, oneshot};
use futures_lite::StreamExt as _;
use std::sync::{Arc, Mutex};
use sw_session_api::{InputFormat, InputStuckOwned, SourceInfoOwned};
use sw_session_host::lock::locked;

/// A source whose recording waits, as it is told while its device tells nothing.
#[derive(Clone)]
pub struct Away {
    /// The source, by [away](crate::sources::away).
    pub info: SourceInfoOwned,
    /// What a sound card records at.
    pub(crate) format: Option<InputFormat>,
    /// The lanes it goes on on.
    pub(crate) lanes: Option<Lanes>,
    /// Why it did not go on though its device came back (TL-4).
    pub(crate) stuck: Option<InputStuckOwned>,
}

/// The recordings that wait for their device, each numbered.
#[derive(Default)]
pub(crate) struct Waits {
    pub(crate) next: u64,
    pub(crate) waiting: Vec<Waiting>,
}

/// A recording of a source that waits.
pub(crate) struct Waiting {
    pub(crate) id: u64,
    pub(crate) away: Away,
    /// Ends the wait.
    pub(crate) stop: oneshot::Sender<()>,
    /// Asks for more tries to go on; `None` for one that tries by itself as long as it waits.
    pub(crate) ask: Option<mpsc::Sender<()>>,
}

/// A recording that waits for its device, told as waiting while this lives.
pub(crate) struct Wait {
    pub(crate) waits: Arc<Mutex<Waits>>,
    pub(crate) id: u64,
    pub(crate) stopped: oneshot::Receiver<()>,
}

impl Wait {
    /// Ready once a caller ended the wait: the recording does not go on by itself.
    pub(crate) async fn stopped(&mut self) {
        // the sender goes only by a send: it is held until then, or until this drops
        (&mut self.stopped).await.ok();
    }

    /// The tries of this recording to go on, which a person can ask for again once they failed.
    pub(crate) fn tries(&self) -> Tries {
        let (ask, asked) = mpsc::channel(0);
        let told = Told { waits: Arc::clone(&self.waits), id: self.id };
        told.change(|wait| wait.ask = Some(ask));
        Tries { told, asked: Asked(asked) }
    }
}

/// The tries of a recording to go on.
pub(crate) struct Tries {
    pub(crate) told: Told,
    pub(crate) asked: Asked,
}

/// Tells when somebody asks for more tries.
pub(crate) struct Asked(mpsc::Receiver<()>);

impl Asked {
    /// Ready each time somebody asks.
    pub(crate) async fn next(&mut self) {
        if self.0.next().await.is_none() {
            // the wait ended, which ends this too
            core::future::pending::<()>().await;
        }
    }
}

/// What is told of a wait while it lasts.
pub(crate) struct Told {
    waits: Arc<Mutex<Waits>>,
    id: u64,
}

impl Told {
    /// Changes the wait as `change` does; `None` once it ended.
    fn change<T>(&self, change: impl FnOnce(&mut Waiting) -> T) -> Option<T> {
        locked(&self.waits).waiting.iter_mut().find(|wait| wait.id == self.id).map(change)
    }

    /// Tells that it did not go on because of `stuck`.
    pub(crate) fn gave_up(&self, stuck: InputStuckOwned) {
        self.change(|wait| wait.away.stuck = Some(stuck));
    }

    /// Tells that it is tried again, where it did not go on before.
    pub(crate) fn begin(&self) {
        self.change(|wait| {
            if let Some(stuck) = &mut wait.away.stuck {
                stuck.is_trying = true;
            }
        });
    }

    /// Ends what [Self::begin] told, where no new reason came of it: it waits for its device. Whether that is news.
    pub(crate) fn settle(&self) -> bool {
        self.change(|wait| wait.away.stuck.take_if(|stuck| stuck.is_trying).is_some()).unwrap_or(false)
    }

    /// Tells that it waits for its device again; whether that is news.
    pub(crate) fn clear(&self) -> bool {
        self.change(|wait| wait.away.stuck.take().is_some()).unwrap_or(false)
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        locked(&self.waits).waiting.retain(|wait| wait.id != self.id);
    }
}

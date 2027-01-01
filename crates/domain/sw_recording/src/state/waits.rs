//! The recordings that wait for their device (REC-19).

use crate::state::lanes::Lanes;
use futures_channel::oneshot;
use std::sync::{Arc, Mutex};
use sw_session_api::{InputFormat, SourceInfoOwned};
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
}

impl Drop for Wait {
    fn drop(&mut self) {
        locked(&self.waits).waiting.retain(|wait| wait.id != self.id);
    }
}

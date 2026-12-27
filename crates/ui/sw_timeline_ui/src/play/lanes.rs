//! The lanes of sound of the project, listed on a thread of their own ([Listing]): the list reads the store, and a
//! window never waits for a disk.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use sw_capture::Captures;
use sw_session_host::{Tasks as _, Threads};
use sw_sound::{LaneSound, Patience, SoundError, Spawn, endless_patience, patience_of_play};

/// A list of the project's lanes on its way.
pub(super) struct Listing {
    lanes: Receiver<Result<Vec<LaneSound>, SoundError>>,
    /// Whether the playhead stands still until it is there: play starts with it.
    pub(super) holds: bool,
}

impl Listing {
    /// Lists the lanes of `captures`; `woken` is called once they are there.
    ///
    /// # Errors
    ///
    /// When the thread does not start.
    pub(super) fn start(captures: &Captures, holds: bool, woken: impl FnOnce() + Send + 'static) -> std::io::Result<Self> {
        let (answer, lanes) = sync_channel(1);
        let captures = captures.clone();
        let list = move || {
            // the panel may be gone; then nobody waits
            answer.send(LaneSound::all(&captures)).ok();
            woken();
        };
        Threads.blocking("sound-lanes", Box::new(list))?;
        Ok(Self { lanes, holds })
    }

    /// The lanes once they are there; none before. With `waits` it waits for them, as a test does whose clock stands.
    ///
    /// # Errors
    ///
    /// Why they could not be listed.
    pub(super) fn poll(&self, waits: bool) -> Option<Result<Vec<LaneSound>, String>> {
        let listed = if waits {
            self.lanes.recv().map_err(TryRecvError::from)
        } else {
            self.lanes.try_recv()
        };
        match listed {
            Ok(lanes) => Some(lanes.map_err(|e| e.to_string())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the thread that lists the sound lanes ended".to_owned())),
        }
    }
}

/// What starts the reader of a lane: a thread of its own.
pub(super) fn readers() -> Spawn {
    Arc::new(|name: &str, work: Box<dyn FnOnce() + Send>| Threads.blocking(name, work))
}

/// How long a mix waits for a slow lane; without an end where a test `waits` for every read.
pub(super) fn patience(waits: bool) -> Patience {
    if waits { endless_patience() } else { patience_of_play() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_on_its_way_holds_up_nobody() {
        let (answer, lanes) = sync_channel(1);
        let listing = Listing { lanes, holds: true };
        assert!(listing.poll(false).is_none(), "the disk is slow: the window draws on");
        answer.send(Ok(Vec::new())).expect("it listens");
        assert!(listing.poll(false).is_some_and(|lanes| lanes.is_ok_and(|lanes| lanes.is_empty())));
    }

    #[test]
    fn a_list_that_never_comes_says_so() {
        let (answer, lanes) = sync_channel::<Result<Vec<LaneSound>, SoundError>>(1);
        drop(answer);
        let listing = Listing { lanes, holds: false };
        let told = listing.poll(false).expect("an answer").err();
        assert_eq!(told.as_deref(), Some("the thread that lists the sound lanes ended"));
    }
}

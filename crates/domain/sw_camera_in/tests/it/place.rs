//! A place in memory for the recording of a camera.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_camera_in::Place;
use sw_capture::{Captures, ClockKey, RunId, Tick, TickSpan};
use sw_session_clock::SessionClock;

/// What came of a recording.
pub(crate) struct Kept {
    captures: Captures,
    nonces: AtomicU64,
    runs: Mutex<Vec<(RunId, TickSpan)>>,
    ended: AtomicBool,
}

impl Kept {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            captures: Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory"),
            nonces: AtomicU64::new(1),
            runs: Mutex::default(),
            ended: AtomicBool::new(false),
        })
    }

    /// The runs put onto the tape.
    pub(crate) fn runs(&self) -> Vec<(RunId, TickSpan)> {
        self.runs.lock().expect("no panic").clone()
    }

    /// Whether the recording was told as ended.
    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

pub(crate) struct NotedPlace {
    kept: Arc<Kept>,
    nonce: u64,
}

impl NotedPlace {
    pub(crate) fn new(kept: &Arc<Kept>) -> Self {
        Self {
            kept: Arc::clone(kept),
            nonce: kept.nonces.fetch_add(1, Ordering::SeqCst),
        }
    }
}

impl Place for NotedPlace {
    fn captures(&self) -> &Captures {
        &self.kept.captures
    }

    fn nonce(&self) -> u64 {
        self.nonce
    }

    fn clock(&self) -> ClockKey {
        self.kept.captures.file_clock(self.nonce)
    }

    fn now(&self) -> Tick {
        Tick(1_700_000_000_000_000_000)
    }

    fn show(&self, _run: RunId) {}

    fn put(&self, wrote: Option<(RunId, TickSpan)>) {
        self.kept.runs.lock().expect("no panic").extend(wrote);
    }

    fn again(&self) -> Option<Box<dyn Place>> {
        Some(Box::new(Self::new(&self.kept)))
    }

    fn goes_on(&self) {}

    fn may_go_on(&self) -> bool {
        true
    }

    fn wait(&self, _run: Option<RunId>) -> Box<dyn Send> {
        Box::new(())
    }

    fn ended(&self) {
        self.kept.ended.store(true, Ordering::SeqCst);
    }
}

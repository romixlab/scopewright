//! What an attachment and its task both know: the decoder as it is now, how fast it decodes, and what ends it.

use crate::attached::Made;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::RunId;
use sw_decode::{Counts, DecoderKind, Halt, Why};
use sw_session_host::lock::locked;

/// What an attachment and its task both know.
pub(crate) struct Shared {
    now: Mutex<Now>,
    /// A job of the decoder as it is now failed or was cancelled.
    is_unsettled: AtomicBool,
    /// The runs of what it made, as it is now, of each run it reads; one that is still written among them.
    outputs: Mutex<Vec<RunId>>,
    /// How fast it decodes.
    pub(crate) counts: Arc<Counts>,
    /// Ends a script at its next step.
    pub(crate) halt: Halt,
}

/// The decoder of an attachment as it is now.
struct Now {
    /// Another one once the text of a script changed, or a file is attached again.
    kind: Arc<DecoderKind>,
    /// The file it was made from and the digest of all it was made of, for one made from a file.
    made: Option<(String, [u8; 8])>,
}

impl Shared {
    /// `made` is the decoder when it is made from a file.
    pub(crate) fn new(kind: Arc<DecoderKind>, made: Option<&Made>, (counts, halt): (Arc<Counts>, Halt)) -> Self {
        let made = made.map(|made| (made.file.clone(), made.digest));
        Self {
            now: Mutex::new(Now { kind, made }),
            is_unsettled: AtomicBool::new(false),
            outputs: Mutex::default(),
            counts,
            halt,
        }
    }

    /// The decoder as it is now.
    pub(crate) fn kind(&self) -> Arc<DecoderKind> {
        Arc::clone(&locked(&self.now).kind)
    }

    /// The runs of what it made, for a decoder that reads them.
    pub(crate) fn outputs(&self) -> Vec<RunId> {
        locked(&self.outputs).clone()
    }

    pub(super) fn set_outputs(&self, runs: Vec<RunId>) {
        *locked(&self.outputs) = runs;
    }

    pub(super) fn set_kind(&self, kind: Arc<DecoderKind>) {
        locked(&self.now).kind = kind;
    }

    /// Whether it is a decoder made from `file`.
    pub(crate) fn is_made_of(&self, file: &str) -> bool {
        locked(&self.now).made.as_ref().is_some_and(|(of, _)| of == file)
    }

    /// Notes whether every job of the decoder as it is now came to its end so far.
    pub(super) fn set_settled(&self, is_settled: bool) {
        self.is_unsettled.store(!is_settled, Ordering::Relaxed);
    }

    /// Has the task decode every run again with `made`. One that decodes the same is left alone, unless a job of it did not
    /// come to its end.
    pub(crate) fn remake(&self, made: &Made) {
        {
            let mut now = locked(&self.now);
            let is_same = now.made.as_ref().is_some_and(|(_, digest)| *digest == made.digest);
            if is_same && !self.is_unsettled.load(Ordering::Relaxed) {
                return;
            }
            *now = Now {
                kind: Arc::clone(&made.kind),
                made: Some((made.file.clone(), made.digest)),
            };
        }
        self.halt.ask(Why::Changed);
    }
}

//! The process's end of the line to the app: what the script says and asks, and what the app says into it.

use crate::flags::Flags;
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use sw_link::WorkOwned;
use sw_link::frame;
use sw_link::script::{AnswerOwned, AskOwned, FromScriptOwned, ToScriptOwned};
use sw_script::{HostError, Steps};
use sw_script_api::TextPlace;
use ww_api::prelude::*;
use ww_si::Millis;

/// How often a script that computes says how many steps it did.
const SAY_EVERY: Millis<u32> = Millis::new(100);

/// What the script's thread waits for.
#[derive(Debug)]
pub(crate) enum Told {
    Answer(AnswerOwned),
    Feed(Vec<WorkOwned>),
    Finish,
}

/// What goes with the next message.
struct Pending {
    steps: Steps,
    said: Instant,
    at: Option<TextPlace>,
}

/// The line, for the script's thread.
pub(crate) struct Line {
    out: Mutex<Box<dyn Write + Send>>,
    told: Mutex<Receiver<Told>>,
    pending: Mutex<Pending>,
    pub(crate) flags: Arc<Flags>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Line {
    pub(crate) fn new(out: Box<dyn Write + Send>, told: Receiver<Told>, flags: Arc<Flags>) -> Self {
        let pending = Pending { steps: Steps::new(0), said: Instant::now(), at: None };
        Self {
            out: Mutex::new(out),
            told: Mutex::new(told),
            pending: Mutex::new(pending),
            flags,
        }
    }

    /// Says `message`. When that fails the app is gone, and nothing goes on.
    pub(crate) fn say(&self, message: &FromScriptOwned) {
        let written = message
            .to_ww_bytes_owned()
            .ok()
            .and_then(|bytes| frame::write(&mut *locked(&self.out), &bytes).ok());
        if written.is_none() {
            self.flags.over();
        }
    }

    /// Asks the app and waits for its answer.
    ///
    /// # Errors
    ///
    /// Those the app answers; [HostError::Stopped] when it is gone.
    pub(crate) fn ask(&self, ask: AskOwned) -> Result<AnswerOwned, HostError> {
        let (steps, at) = {
            let mut pending = locked(&self.pending);
            pending.said = Instant::now();
            (std::mem::take(&mut pending.steps), pending.at.take())
        };
        self.say(&FromScriptOwned::Ask { at, steps, ask });
        match self.told() {
            Some(Told::Answer(AnswerOwned::Failed { why })) => Err(HostError::Failed(why.into_inner())),
            Some(Told::Answer(AnswerOwned::Stopped)) | None => Err(HostError::Stopped),
            Some(Told::Answer(answer)) => Ok(answer),
            Some(Told::Feed(_) | Told::Finish) => Err(confused()),
        }
    }

    /// What the app says next to the script's thread; `None` once it is gone.
    pub(crate) fn told(&self) -> Option<Told> {
        locked(&self.told).recv().ok()
    }

    /// Notes where the script is, for the next ask.
    pub(crate) fn at(&self, place: TextPlace) {
        locked(&self.pending).at = Some(place);
    }

    /// Counts `steps`, and says them now and then.
    pub(crate) fn count(&self, steps: Steps) {
        let mut pending = locked(&self.pending);
        pending.steps = Steps::new(pending.steps.get().saturating_add(steps.get()));
        if pending.said.elapsed() < Duration::from(SAY_EVERY) {
            return;
        }
        pending.said = Instant::now();
        let steps = std::mem::take(&mut pending.steps);
        drop(pending);
        self.say(&FromScriptOwned::Steps { steps });
    }
}

/// The app answered what was not asked.
pub(crate) fn confused() -> HostError {
    HostError::Failed("the app gave another answer than the one asked for".to_owned())
}

/// Reads what the app says until it is gone: orders into `flags`, all else to the script's thread.
pub(crate) fn listen(from: &mut impl Read, flags: &Flags, told: &SyncSender<Told>) {
    while let Ok(Some(frame)) = frame::read(from) {
        let Ok(message) = ToScriptOwned::from_ww_bytes_owned(&frame) else {
            break;
        };
        let tell = match message {
            ToScriptOwned::Stop => {
                flags.stop();
                continue;
            }
            ToScriptOwned::Over => {
                flags.over();
                continue;
            }
            ToScriptOwned::Hold { is_held } => {
                flags.hold(is_held);
                continue;
            }
            ToScriptOwned::Answer { answer } => Told::Answer(answer),
            ToScriptOwned::Feed { batch } => Told::Feed(batch.into_inner()),
            ToScriptOwned::Finish => Told::Finish,
            ToScriptOwned::Start { .. } | ToScriptOwned::Unknown(_) => break,
        };
        if told.send(tell).is_err() {
            break;
        }
    }
    flags.over();
}

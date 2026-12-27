//! The process's end of the line to the app: what the script says and asks, and what the app says into it.

use crate::flags::Flags;
use core::fmt;
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use sw_link::WorkOwned;
use sw_link::frame::{self, FrameError};
use sw_link::script::{AnswerOwned, AskOwned, FlatOwned, FromScriptOwned, ToScriptOwned};
use sw_script::{HostError, Steps};
use sw_script_api::TextPlace;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How often a script that computes says how many steps it did.
const SAY_EVERY: Millis<u32> = Millis::new(100);

/// What the script's thread waits for.
#[derive(Debug)]
pub(crate) enum Told {
    Answer(AnswerOwned),
    Feed(Vec<WorkOwned>),
    Finish,
    Show(FlatOwned),
    Sum(FlatOwned, Count<Item, u64>),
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

/// A message has more bytes than one may have; nothing of it went out.
#[derive(Debug)]
pub(crate) struct TooLong;

impl fmt::Display for TooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "that is too much at once: a script and the app exchange at most {} bytes", frame::FRAME_MAX)
    }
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

    /// Says `message`, one that is never too long.
    pub(crate) fn say(&self, message: &FromScriptOwned) {
        if self.try_say(message).is_err() {
            self.flags.over();
        }
    }

    /// Says `message`. When that fails otherwise than by its length, the app is gone and nothing goes on.
    ///
    /// # Errors
    ///
    /// [TooLong]: the app did not hear of it, and the script can go on.
    pub(crate) fn try_say(&self, message: &FromScriptOwned) -> Result<(), TooLong> {
        let written = message.to_ww_bytes_owned().ok().map(|bytes| frame::write(&mut *locked(&self.out), &bytes));
        match written {
            Some(Ok(())) => Ok(()),
            Some(Err(FrameError::TooLong)) => Err(TooLong),
            Some(Err(FrameError::Io(_))) | None => {
                self.flags.over();
                Ok(())
            }
        }
    }

    /// Asks the app and waits for its answer.
    ///
    /// # Errors
    ///
    /// Those the app answers; [HostError::Stopped] when it is gone; [HostError::Failed] for an ask that is too long.
    pub(crate) fn ask(&self, ask: AskOwned) -> Result<AnswerOwned, HostError> {
        let (steps, at) = {
            let mut pending = locked(&self.pending);
            pending.said = Instant::now();
            (std::mem::take(&mut pending.steps), pending.at.take())
        };
        if let Err(error) = self.try_say(&FromScriptOwned::Ask { at, steps, ask }) {
            // they go with the next one
            let mut pending = locked(&self.pending);
            pending.steps = Steps::new(pending.steps.get().saturating_add(steps.get()));
            pending.at = pending.at.or(at);
            return Err(HostError::Failed(error.to_string()));
        }
        match self.told() {
            Some(Told::Answer(AnswerOwned::Failed { why })) => Err(HostError::Failed(why.into_inner())),
            Some(Told::Answer(AnswerOwned::Stopped)) | None => Err(HostError::Stopped),
            Some(Told::Answer(answer)) => Ok(answer),
            Some(Told::Feed(_) | Told::Finish | Told::Show(_) | Told::Sum(..)) => Err(confused()),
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
        if is_order(&message, flags) {
            continue;
        }
        let Some(tell) = for_the_script(message) else {
            break;
        };
        if told.send(tell).is_err() {
            break;
        }
    }
    flags.over();
}

/// Does `message` on `flags` when it is an order, which does not wait for the script's thread; whether it is one.
fn is_order(message: &ToScriptOwned, flags: &Flags) -> bool {
    match message {
        ToScriptOwned::Stop => flags.stop(),
        ToScriptOwned::Over => flags.over(),
        ToScriptOwned::Hold { is_held } => flags.hold(*is_held),
        _ => return false,
    }
    true
}

/// What the script's thread is told by `message`; `None` for one that has no place after the start.
fn for_the_script(message: ToScriptOwned) -> Option<Told> {
    match message {
        ToScriptOwned::Answer { answer } => Some(Told::Answer(answer)),
        ToScriptOwned::Feed { batch } => Some(Told::Feed(batch.into_inner())),
        ToScriptOwned::Finish => Some(Told::Finish),
        ToScriptOwned::Show { items } => Some(Told::Show(items)),
        ToScriptOwned::Sum { first, count } => Some(Told::Sum(first, count)),
        ToScriptOwned::Stop
        | ToScriptOwned::Over
        | ToScriptOwned::Hold { .. }
        | ToScriptOwned::Start { .. }
        | ToScriptOwned::Unknown(_) => None,
    }
}

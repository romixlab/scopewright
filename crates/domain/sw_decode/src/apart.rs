//! A decoder in the app on a thread of its own: a crash ends that thread, and one that hangs is left behind on it.

use crate::pass::DecodeError;
use crate::running::{Fed, Host};
use core::fmt;
use core::time::Duration;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use sw_decode_api::DecoderKind;
use sw_link::{Engine, EngineError, StepOwned, WorkOwned};
use ww_si::Millis;

/// The stack of the thread of a decoder made at run time, in bytes: as much as a script's run has, since a value within
/// a script's limits nests as deep here. Only what is used takes memory.
const MADE_STACK_SIZE: usize = 256 * 1024 * 1024;

/// How a decoder fails in the app.
#[derive(Debug)]
pub enum AppError {
    /// It crashed.
    Crashed,
    /// It gave no answer for so long.
    Hangs {
        /// How long it was waited for.
        after: Millis<u32>,
    },
    /// It hung before, and cannot be stopped.
    HungBefore,
    /// The app has no thread for it.
    Thread(std::io::Error),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crashed => f.write_str("the decoder crashed"),
            Self::Hangs { after } => write!(f, "the decoder hangs: no answer for {:?}", Duration::from(*after)),
            Self::HungBefore => f.write_str("the decoder hung before: start the app again to use it"),
            Self::Thread(error) => write!(f, "the decoder got no thread: {error}"),
        }
    }
}

impl core::error::Error for AppError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Thread(error) => Some(error),
            Self::Crashed | Self::Hangs { .. } | Self::HungBefore => None,
        }
    }
}

enum Ask {
    Feed(Vec<WorkOwned>),
    Finish,
}

/// What a decoder made of one [Ask]; `None` once it is made itself.
type Answer = Result<Option<Fed>, EngineError>;

/// One decoder on its thread, which ends once this is dropped and the decoder returned.
pub(crate) struct Apart {
    id: String,
    host: Arc<Host>,
    asks: SyncSender<Ask>,
    /// Closed when the thread ends.
    answers: Receiver<Answer>,
}

impl Apart {
    /// Makes `kind` with `params` for `host`, whose patience it has for each answer.
    pub(crate) fn start(kind: Arc<DecoderKind>, params: &[u8], host: &Arc<Host>) -> Result<Self, DecodeError> {
        let id = kind.about.id.clone().into_owned();
        if host.has_hung(&id) {
            return Err(AppError::HungBefore.into());
        }
        let (asks, asked) = sync_channel(1);
        let (answer, answers) = sync_channel(1);
        let params = params.to_vec();
        let mut thread = std::thread::Builder::new().name("decoder".to_owned());
        if !kind.is_linked() {
            thread = thread.stack_size(MADE_STACK_SIZE);
        }
        thread.spawn(move || run(kind, &params, (&asked, &answer))).map_err(AppError::Thread)?;
        let apart = Self { id, host: Arc::clone(host), asks, answers };
        apart.answer()?;
        Ok(apart)
    }

    /// Feeds it `batch`, or its first part; after an error it is not to be used again.
    pub(crate) fn feed(&self, batch: Vec<WorkOwned>) -> Result<Fed, DecodeError> {
        self.ask(Ask::Feed(batch))
    }

    /// Tells it that nothing more comes.
    pub(crate) fn finish(self) -> Result<StepOwned, DecodeError> {
        self.ask(Ask::Finish).map(|fed| fed.step)
    }

    fn ask(&self, ask: Ask) -> Result<Fed, DecodeError> {
        self.asks.send(ask).or(Err(AppError::Crashed))?;
        self.answer()?.ok_or(DecodeError::App(AppError::Crashed))
    }

    fn answer(&self) -> Result<Option<Fed>, DecodeError> {
        match self.answers.recv_timeout(Duration::from(self.host.patience)) {
            Ok(answer) => Ok(answer?),
            Err(RecvTimeoutError::Timeout) => {
                self.host.hangs(&self.id);
                Err(AppError::Hangs { after: self.host.patience }.into())
            }
            Err(RecvTimeoutError::Disconnected) => Err(AppError::Crashed.into()),
        }
    }
}

/// The thread: makes the decoder and answers what is `asked`, until it is finished, fails or nobody asks any more.
fn run(kind: Arc<DecoderKind>, params: &[u8], (asked, answer): (&Receiver<Ask>, &SyncSender<Answer>)) {
    let mut engine = match Engine::new(kind, params) {
        Ok(engine) => engine,
        Err(error) => {
            // nobody listens any more once the host gave up
            answer.send(Err(error)).ok();
            return;
        }
    };
    let mut made = Ok(None);
    while answer.send(made).is_ok() {
        made = match asked.recv() {
            Ok(Ask::Feed(batch)) => engine.feed_part(&batch).map(|part| Some(part.into())),
            Ok(Ask::Finish) => {
                answer.send(engine.finish().map(|step| Some(step.into()))).ok();
                return;
            }
            Err(_gone) => return,
        };
    }
}

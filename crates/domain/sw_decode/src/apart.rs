//! A decoder in the app on a thread of its own: a crash ends that thread, and one that hangs is left behind on it.

use crate::pass::DecodeError;
use crate::running::Host;
use core::time::Duration;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use sw_decode_api::DecoderKind;
use sw_link::{Engine, EngineError, StepOwned, WorkOwned};

enum Ask {
    Feed(Vec<WorkOwned>),
    Finish,
}

/// What a decoder made of one [Ask]; `None` once it is made itself.
type Answer = Result<Option<StepOwned>, EngineError>;

/// One decoder on its thread, which ends once this is dropped and the decoder returned.
pub(crate) struct Apart {
    id: &'static str,
    host: Arc<Host>,
    asks: SyncSender<Ask>,
    /// Closed when the thread ends.
    answers: Receiver<Answer>,
}

impl Apart {
    /// Makes `kind` with `params` for `host`, whose patience it has for each answer.
    pub(crate) fn start(kind: &'static DecoderKind, params: &[u8], host: &Arc<Host>) -> Result<Self, DecodeError> {
        let id = kind.about.id;
        if host.has_hung(id) {
            return Err(DecodeError::HungBefore);
        }
        let (asks, asked) = sync_channel(1);
        let (answer, answers) = sync_channel(1);
        let params = params.to_vec();
        let thread = std::thread::Builder::new().name("decoder".to_owned());
        thread.spawn(move || run(kind, &params, (&asked, &answer))).map_err(DecodeError::Thread)?;
        let apart = Self { id, host: Arc::clone(host), asks, answers };
        apart.answer()?;
        Ok(apart)
    }

    /// Feeds it `batch`; after an error it is not to be used again.
    pub(crate) fn feed(&self, batch: Vec<WorkOwned>) -> Result<StepOwned, DecodeError> {
        self.ask(Ask::Feed(batch))
    }

    /// Tells it that nothing more comes.
    pub(crate) fn finish(self) -> Result<StepOwned, DecodeError> {
        self.ask(Ask::Finish)
    }

    fn ask(&self, ask: Ask) -> Result<StepOwned, DecodeError> {
        self.asks.send(ask).or(Err(DecodeError::Crashed))?;
        self.answer()?.ok_or(DecodeError::Crashed)
    }

    fn answer(&self) -> Result<Option<StepOwned>, DecodeError> {
        match self.answers.recv_timeout(Duration::from(self.host.patience)) {
            Ok(answer) => Ok(answer?),
            Err(RecvTimeoutError::Timeout) => {
                self.host.hangs(self.id);
                Err(DecodeError::Hangs { after: self.host.patience })
            }
            Err(RecvTimeoutError::Disconnected) => Err(DecodeError::Crashed),
        }
    }
}

/// The thread: makes the decoder and answers what is `asked`, until it is finished, fails or nobody asks any more.
fn run(kind: &'static DecoderKind, params: &[u8], (asked, answer): (&Receiver<Ask>, &SyncSender<Answer>)) {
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
            Ok(Ask::Feed(batch)) => engine.feed(&batch).map(Some),
            Ok(Ask::Finish) => {
                answer.send(engine.finish().map(Some)).ok();
                return;
            }
            Err(_gone) => return,
        };
    }
}

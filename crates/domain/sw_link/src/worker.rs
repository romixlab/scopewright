//! The host's side: a worker process of this machine, asked over its standard input and output.

use crate::frame::{self, FrameError};
use crate::message::{AnswerOwned, RequestOwned, StepOwned, WorkOwned};
use core::fmt;
use core::time::Duration;
use std::io;
use std::path::Path;
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use sw_process::{Death, Running};
use ww_api::prelude::*;
use ww_si::{Bytes, Millis};

/// The memory of a worker where its host sets the limit (Windows): that of its decoder and 64 MiB of the program.
const PROCESS_MAX: Bytes<u64> = Bytes::new(crate::MEMORY_MAX.get() + (64 << 20));

/// A worker did not do what it was asked: it is gone then.
#[derive(Debug)]
pub enum WorkerError {
    /// Its program did not start.
    Start(io::Error),
    /// The connection to it failed.
    Frame(FrameError),
    /// A message does not serialize or read.
    Message(ShrinkWrapError),
    /// It ended without an answer, of this: the decoder in it crashed.
    Ended(Death),
    /// It gave no answer for so long.
    Hangs {
        /// How long it was waited for.
        after: Millis<u32>,
    },
    /// It refused, for this reason.
    Refused(String),
    /// It answered something else than was asked.
    Confused,
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start(error) => write!(f, "the decoder's process did not start: {error}"),
            Self::Frame(error) => write!(f, "the decoder's process: {error}"),
            Self::Message(error) => write!(f, "a message with the decoder's process is garbled: {error}"),
            Self::Ended(why @ (Death::Memory | Death::Stack)) => write!(f, "the decoder crashed: {why}"),
            Self::Ended(_) => f.write_str("the decoder crashed"),
            Self::Hangs { after } => write!(f, "the decoder hangs: no answer for {:?}", Duration::from(*after)),
            Self::Refused(why) => f.write_str(why),
            Self::Confused => f.write_str("the decoder's process gave the wrong answer"),
        }
    }
}

impl core::error::Error for WorkerError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Start(error) => Some(error),
            Self::Frame(error) => Some(error),
            Self::Message(error) => Some(error),
            Self::Ended(_) | Self::Hangs { .. } | Self::Refused(_) | Self::Confused => None,
        }
    }
}

/// One decoder in a process of its own. Every call blocks until the process answers; dropping it ends the process.
#[derive(Debug)]
pub struct Worker {
    /// Its process, until it is found to be gone.
    running: Option<Running>,
    to: ChildStdin,
    /// How long it may take for one answer.
    patience: Millis<u32>,
    /// One message each, read on a thread of its own so that a wait can end; closed when the process ends.
    answers: Receiver<Result<Vec<u8>, FrameError>>,
}

impl Worker {
    /// Starts `program` and makes decoder `id` with `params` in it; it may take `patience` for each answer.
    ///
    /// # Errors
    ///
    /// [WorkerError::Start] when the program does not start, [WorkerError::Refused] when it does not make the decoder.
    pub fn start(program: &Path, (id, params): (&str, &[u8]), patience: Millis<u32>) -> Result<Self, WorkerError> {
        let decoder = MaxLen::new(id.to_owned()).map_err(WorkerError::Message)?;
        let params = MaxLen::new(params.to_vec()).map_err(WorkerError::Message)?;
        let mut worker = Self::spawn(program, patience)?;
        match worker.ask(&RequestOwned::Open { contract: sw_decode_api::VERSION, decoder, params })? {
            AnswerOwned::Ready => Ok(worker),
            other => Err(unexpected(other)),
        }
    }

    fn spawn(program: &Path, patience: Millis<u32>) -> Result<Self, WorkerError> {
        let (running, to, from) = sw_process::start(program, &[], PROCESS_MAX).map_err(WorkerError::Start)?;
        let (sender, answers) = sync_channel(1);
        let reader = std::thread::Builder::new().name("decoder-worker".to_owned());
        reader.spawn(move || forward(from, &sender)).map_err(WorkerError::Start)?;
        Ok(Self { running: Some(running), to, patience, answers })
    }

    /// Feeds its decoder `batch`.
    ///
    /// # Errors
    ///
    /// [WorkerError]; drop the worker then.
    pub fn feed(&mut self, batch: Vec<WorkOwned>) -> Result<StepOwned, WorkerError> {
        let batch = MaxLen::new(batch).map_err(WorkerError::Message)?;
        self.step(&RequestOwned::Feed { batch })
    }

    /// Tells its decoder that nothing more comes, then ends the process.
    ///
    /// # Errors
    ///
    /// [WorkerError] when the decoder did not end well.
    pub fn finish(mut self) -> Result<StepOwned, WorkerError> {
        self.step(&RequestOwned::Finish)
    }

    fn step(&mut self, request: &RequestOwned) -> Result<StepOwned, WorkerError> {
        match self.ask(request)? {
            AnswerOwned::Stepped { step } => Ok(step),
            other => Err(unexpected(other)),
        }
    }

    fn ask(&mut self, request: &RequestOwned) -> Result<AnswerOwned, WorkerError> {
        let bytes = request.to_ww_bytes_owned().map_err(WorkerError::Message)?;
        match frame::write(&mut self.to, &bytes) {
            Err(FrameError::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => return Err(self.ended()),
            written => written.map_err(WorkerError::Frame)?,
        }
        match self.answers.recv_timeout(Duration::from(self.patience)) {
            Ok(message) => AnswerOwned::from_ww_bytes_owned(&message.map_err(WorkerError::Frame)?).map_err(WorkerError::Message),
            Err(RecvTimeoutError::Timeout) => Err(WorkerError::Hangs { after: self.patience }),
            Err(RecvTimeoutError::Disconnected) => Err(self.ended()),
        }
    }

    /// Why the process, whose streams have closed, is gone.
    fn ended(&mut self) -> WorkerError {
        let ended = self.running.take().map(Running::gone);
        WorkerError::Ended(ended.map_or(Death::Done, |end| end.death))
    }
}

/// Sends every message of `from` on, until it ends or nobody listens.
fn forward(mut from: ChildStdout, answers: &SyncSender<Result<Vec<u8>, FrameError>>) {
    while let Some(message) = frame::read(&mut from).transpose() {
        let failed = message.is_err();
        if answers.send(message).is_err() || failed {
            return;
        }
    }
}

/// What `answer`, not the one that belongs to the request, says.
fn unexpected(answer: AnswerOwned) -> WorkerError {
    match answer {
        AnswerOwned::Refused { reason } => WorkerError::Refused(reason.into_inner()),
        AnswerOwned::Ready | AnswerOwned::Stepped { .. } | AnswerOwned::Unknown(_) => WorkerError::Confused,
    }
}

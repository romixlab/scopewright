//! The process of an import, as the app holds it. Nothing it says is trusted, and nothing it does or leaves undone
//! makes the app wait: its input has a writer thread, its output a reader thread, and both end with it.

use super::IMPORT_ARG;
use super::error::{ImportError, nonsense};
use super::message::{AnswerOwned, RequestOwned, size};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::Duration;
use sw_link::frame::{self, FrameError};
use sw_process::Running;
use ww_api::prelude::*;
use ww_si::{Bytes, Millis};

/// How long the app waits for an answer before it looks whether the import is to stop.
pub(crate) const TICK: Millis<u32> = Millis::new(20);
/// What the process takes where the app holds the limit (Windows and macOS): that of its reader and 64 MiB besides.
const PROCESS_MAX: Bytes<u64> = Bytes::new(sw_link::MEMORY_MAX.get() + (64 << 20));

/// What a process may take.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// The time for one answer.
    pub(crate) patience: Millis<u32>,
    /// The bytes of one answer; more than a frame holds is refused before.
    pub(crate) answer_max: Bytes<u64>,
}

/// What the reader thread gives.
enum Heard {
    Said(Box<AnswerOwned>),
    /// It is no message, for this reason.
    Garbled(String),
}

/// The connection to one process; dropped, the process is ended.
pub(crate) struct Lane {
    /// The process, until it is found to be gone; none for a stand-in of the tests.
    running: Option<Running>,
    to: SyncSender<Vec<u8>>,
    from: Receiver<Heard>,
    /// How long the process may take for one answer.
    patience: Millis<u32>,
    /// How long it was waited for the next one. A sum of waits, so an app that was busy or asleep counts for nothing.
    silent: Millis<u32>,
}

impl Lane {
    /// Starts `program` as the reader of an import.
    ///
    /// # Errors
    ///
    /// [ImportError::Start].
    pub(crate) fn start(program: &Path, limits: Limits) -> Result<Self, ImportError> {
        let started = sw_process::start(program, &[IMPORT_ARG], PROCESS_MAX);
        let (running, input, output) = started.map_err(ImportError::Start)?;
        Self::over(Some(running), (output, input), limits)
    }

    /// The connection over these streams, of `running`: what the other side says, and where it listens.
    ///
    /// # Errors
    ///
    /// [ImportError::Start] when the system gives no thread.
    pub(crate) fn over(
        running: Option<Running>,
        (output, input): (impl Read + Send + 'static, impl Write + Send + 'static),
        limits: Limits,
    ) -> Result<Self, ImportError> {
        // one each: the process answers all before it is asked again
        let (to, requests) = sync_channel(1);
        let (say, from) = sync_channel(1);
        let Limits { patience, answer_max } = limits;
        let thread = |name: &str| std::thread::Builder::new().name(name.to_owned());
        thread("import-write").spawn(move || write(input, &requests)).map_err(ImportError::Start)?;
        thread("import-read").spawn(move || read(output, &say, answer_max)).map_err(ImportError::Start)?;
        Ok(Self { running, to, from, patience, silent: Millis::new(0) })
    }

    /// Sends `request`, without waiting.
    ///
    /// # Errors
    ///
    /// [ImportError::Nonsense] for a process that answered without reading, or a request that does not serialize.
    pub(crate) fn ask(&mut self, request: &RequestOwned) -> Result<(), ImportError> {
        let bytes = request.to_ww_bytes_owned().map_err(|error| nonsense(format_args!("it cannot be asked: {error}")))?;
        self.silent = Millis::new(0);
        // one that is gone is told by the next `hear`, with why
        match self.to.try_send(bytes) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => Ok(()),
            Err(TrySendError::Full(_)) => Err(nonsense("it answers what it did not read")),
        }
    }

    /// The next answer; `None` when none came for a moment.
    ///
    /// # Errors
    ///
    /// [ImportError::Hangs] once it was silent for too long, [ImportError::Gone] when it ended, and
    /// [ImportError::Nonsense] when it said what is no message.
    pub(crate) fn hear(&mut self) -> Result<Option<AnswerOwned>, ImportError> {
        match self.from.recv_timeout(Duration::from(TICK)) {
            Ok(Heard::Said(answer)) => {
                self.silent = Millis::new(0);
                Ok(Some(*answer))
            }
            Ok(Heard::Garbled(why)) => Err(nonsense(why)),
            Err(RecvTimeoutError::Timeout) if self.silent >= self.patience => Err(ImportError::Hangs { after: self.patience }),
            Err(RecvTimeoutError::Timeout) => {
                self.silent = self.silent.saturating_add(TICK);
                Ok(None)
            }
            Err(RecvTimeoutError::Disconnected) => Err(self.gone()),
        }
    }

    fn gone(&mut self) -> ImportError {
        let why = self
            .running
            .take()
            .map_or_else(|| "it ended".to_owned(), |running| running.gone().death.to_string());
        ImportError::Gone { why }
    }
}

/// Writes each request until the process or the app's side is gone; the process sees its input closed then.
fn write(input: impl Write, requests: &Receiver<Vec<u8>>) {
    let mut input = BufWriter::new(input);
    for request in requests {
        if frame::write(&mut input, &request).is_err() {
            return;
        }
    }
}

/// Reads each answer until the process or the app's side is gone. A frame that breaks off is the end of the process.
/// A message over `answer_max` is not decoded: its lists may take many times its bytes.
fn read(output: impl Read, say: &SyncSender<Heard>, answer_max: Bytes<u64>) {
    let mut output = BufReader::new(output);
    loop {
        let heard = match frame::read(&mut output) {
            Ok(Some(message)) if size(message.len()) > answer_max => {
                Heard::Garbled(format!("a message is longer than {} bytes", answer_max.get()))
            }
            Ok(Some(message)) => match AnswerOwned::from_ww_bytes_owned(&message) {
                Ok(answer) => Heard::Said(Box::new(answer)),
                Err(error) => Heard::Garbled(error.to_string()),
            },
            Err(error @ FrameError::TooLong) => Heard::Garbled(error.to_string()),
            Ok(None) | Err(FrameError::Io(_)) => return,
        };
        let is_last = matches!(heard, Heard::Garbled(_));
        if say.send(heard).is_err() || is_last {
            return;
        }
    }
}

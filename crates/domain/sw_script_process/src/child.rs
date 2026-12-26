//! One process of a script, as the app holds it. Nothing it says is trusted, and nothing it does or leaves undone makes
//! the app wait: its input has a writer thread, its output a reader thread, and both end with it.

use crate::line::TooLong;
use crate::serve::{SCRIPT_ARG, STACK_SIZE};
use core::fmt;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};
use sw_link::frame::{self, FRAME_MAX};
use sw_link::script::{AnswerOwned, FromScriptOwned, PurposeOwned, TEXT_MAX, ToScriptOwned, VERSION};
use sw_process::Running;
use sw_script::{Fault, FaultKind, Go, Limits};
use ww_api::prelude::*;
use ww_si::{Bytes, Millis};

/// How long the app waits for a message before it looks whether the script is to end or to wait.
pub(crate) const TICK: Millis<u32> = Millis::new(20);
/// How long a script may go on after the app told it to end.
pub(crate) const GRACE: Millis<u32> = Millis::new(2_000);
/// Most messages on their way to the process. It reads them at once, whatever the script does, so more are waiting only
/// when it does not read at all.
const WRITES_MAX: usize = 8;
/// What the process takes beside the script and its stack, where the app holds the limit (Windows and macOS).
const OWN_MEMORY: Bytes<u64> = Bytes::new(64 * 1_024 * 1_024);

/// What the reader thread gives.
enum Heard {
    Said(Box<FromScriptOwned>),
    /// It is no message, for this reason.
    Garbled(String),
}

/// The process of one script; dropped, it is ended.
pub(crate) struct Child {
    running: Option<Running>,
    to: SyncSender<Vec<u8>>,
    from: Receiver<Heard>,
}

/// A fault of the process, not of the script.
pub(crate) fn died(why: impl fmt::Display) -> Fault {
    Fault { kind: FaultKind::Died, at: None, message: why.to_string() }
}

/// The script was stopped.
pub(crate) fn stopped() -> Fault {
    Fault {
        kind: FaultKind::Stopped,
        at: None,
        message: "stopped".to_owned(),
    }
}

/// The process did not end by itself in time.
pub(crate) fn hangs() -> Fault {
    died(format_args!(
        "the script did not stop within {:?}, so the app ended its process",
        Duration::from(GRACE)
    ))
}

impl Child {
    /// Starts `program` for `text`. `on_gone` is called once the process went without saying that the script ended.
    ///
    /// # Errors
    ///
    /// A fault that says why it did not start.
    pub(crate) fn start(
        program: Option<&Path>,
        (text, limits, purpose): (&str, &Limits, PurposeOwned),
        on_gone: impl FnOnce() + Send + 'static,
    ) -> Result<Self, Fault> {
        let program = program.ok_or_else(|| died("scripts cannot run: the app does not know where its own program is"))?;
        let text = MaxLen::new(text.to_owned()).ok().ok_or_else(|| Fault {
            kind: FaultKind::Limit,
            at: None,
            message: format!("a script has at most {TEXT_MAX} bytes"),
        })?;
        let limits = crate::words::limits(limits);
        let memory = limits.memory_max.get().saturating_add(OWN_MEMORY.get()).saturating_add(u64::from(STACK_SIZE.get()));
        let not_started = |error: std::io::Error| died(format_args!("the script's process `{}` did not start: {error}", program.display()));
        let (running, input, output) = sw_process::start(program, &[SCRIPT_ARG], Bytes::new(memory)).map_err(not_started)?;
        let (to, writes) = sync_channel(WRITES_MAX);
        let (say, from) = sync_channel(1);
        let thread = |name: &str| std::thread::Builder::new().name(name.to_owned());
        thread("script-write").spawn(move || write(input, &writes)).map_err(not_started)?;
        thread("script-read").spawn(move || read(output, &say, on_gone)).map_err(not_started)?;
        let mut child = Self { running: Some(running), to, from };
        child.say(&ToScriptOwned::Start { contract: VERSION, text, limits, purpose })?;
        Ok(child)
    }

    /// Sends `message`, without waiting.
    ///
    /// # Errors
    ///
    /// The fault of a process that reads nothing, and [FaultKind::Limit] for a message that is too long.
    pub(crate) fn say(&mut self, message: &ToScriptOwned) -> Result<(), Fault> {
        let bytes = encoded(message)?;
        if bytes.len() > FRAME_MAX {
            return Err(Fault { kind: FaultKind::Limit, at: None, message: TooLong.to_string() });
        }
        self.send(bytes)
    }

    /// Answers what the script asked. An answer too long for a message is an error of that call, and the script goes on.
    ///
    /// # Errors
    ///
    /// Those of [Self::say].
    pub(crate) fn answer(&mut self, answer: AnswerOwned) -> Result<(), Fault> {
        let bytes = encoded(&ToScriptOwned::Answer { answer })?;
        if bytes.len() > FRAME_MAX {
            let why = crate::words::cut(&TooLong.to_string());
            return self.say(&ToScriptOwned::Answer { answer: AnswerOwned::Failed { why } });
        }
        self.send(bytes)
    }

    fn send(&mut self, bytes: Vec<u8>) -> Result<(), Fault> {
        // one that is gone is told by the next `hear`, with why
        match self.to.try_send(bytes) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => Ok(()),
            Err(TrySendError::Full(_)) => Err(died("the script's process does not read what the app says")),
        }
    }

    /// The next message, waited for up to `wait`; `None` when none came.
    ///
    /// # Errors
    ///
    /// The fault of a process that is gone, or that says what is no message.
    pub(crate) fn hear(&mut self, wait: Millis<u32>) -> Result<Option<FromScriptOwned>, Fault> {
        match self.from.recv_timeout(Duration::from(wait)) {
            Ok(Heard::Said(said)) => match *said {
                FromScriptOwned::Refused { reason } => Err(died(format_args!("the script's process refused: {}", *reason))),
                said => Ok(Some(said)),
            },
            Ok(Heard::Garbled(why)) => Err(garbled(why)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(self.gone()),
        }
    }

    /// The next message, for at most `patience`. While it waits it asks `go`, and tells the script to end at [Go::End].
    ///
    /// # Errors
    ///
    /// Those of [Self::hear], and the fault of a process that gives no answer in time or does not end.
    pub(crate) fn hear_within(&mut self, patience: Millis<u32>, go: &dyn Fn() -> Go) -> Result<FromScriptOwned, Fault> {
        let mut ends = Ends::default();
        let patience = Duration::from(patience);
        let until = Instant::now() + patience;
        loop {
            if let Some(said) = self.hear(TICK)? {
                return Ok(said);
            }
            if go() == Go::End {
                ends.tell(self, false)?;
            }
            if ends.is_late() {
                return Err(Fault { kind: FaultKind::Stopped, ..hangs() });
            }
            if Instant::now() > until {
                return Err(died(format_args!("the script gave no answer for {patience:?}, so the app ended its process")));
            }
        }
    }

    /// Why the process is gone.
    fn gone(&mut self) -> Fault {
        match self.running.take() {
            Some(running) => died(format_args!("the script's process is gone: {}", running.gone().death)),
            None => died("the script's process is gone"),
        }
    }
}

fn encoded(message: &ToScriptOwned) -> Result<Vec<u8>, Fault> {
    let bytes = message.to_ww_bytes_owned();
    bytes.map_err(|error| died(format_args!("the app could not write to the script's process: {error:?}")))
}

/// The process said what it may not: it is not what the app started any more.
pub(crate) fn garbled(why: impl fmt::Display) -> Fault {
    died(format_args!("the script's process spoke nonsense, so the app ended it: {why}"))
}

/// Writes each message until the process or the app's side is gone; the process sees its input closed then.
fn write(input: ChildStdin, messages: &Receiver<Vec<u8>>) {
    let mut input = BufWriter::new(input);
    for message in messages {
        if frame::write(&mut input, &message).is_err() {
            return;
        }
    }
}

/// Reads each message until the script ended or the process is gone.
fn read(output: ChildStdout, say: &SyncSender<Heard>, on_gone: impl FnOnce()) {
    let mut output = BufReader::new(output);
    loop {
        let heard = match frame::read(&mut output) {
            Ok(Some(message)) => match FromScriptOwned::from_ww_bytes_owned(&message) {
                Ok(said) => Heard::Said(Box::new(said)),
                Err(error) => Heard::Garbled(format!("{error:?}")),
            },
            Err(frame::FrameError::TooLong) => Heard::Garbled(frame::FrameError::TooLong.to_string()),
            Ok(None) | Err(frame::FrameError::Io(_)) => return on_gone(),
        };
        let is_garbled = matches!(heard, Heard::Garbled(_));
        let is_last = matches!(&heard, Heard::Said(said) if matches!(**said, FromScriptOwned::Ended { .. }));
        if is_garbled {
            say.send(heard).ok();
            return on_gone();
        }
        if say.send(heard).is_err() || is_last {
            return;
        }
    }
}

/// How a script is told to end, and how long it may take.
#[derive(Default)]
pub(crate) struct Ends {
    /// What it was told last, and since when.
    told: Option<(Told, Instant)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    Stop,
    Over,
}

impl Ends {
    /// Tells the script to end, once; `is_cleaning` while its `on_end` runs, whose time is over then.
    ///
    /// # Errors
    ///
    /// Those of [Child::say].
    pub(crate) fn tell(&mut self, child: &mut Child, is_cleaning: bool) -> Result<(), Fault> {
        let (now, message) = if is_cleaning {
            (Told::Over, ToScriptOwned::Over)
        } else {
            (Told::Stop, ToScriptOwned::Stop)
        };
        if self.told.is_some_and(|(told, _)| told == now) {
            return Ok(());
        }
        self.told = Some((now, Instant::now()));
        child.say(&message)
    }

    /// The script's `on_end` starts, which has a time of its own.
    pub(crate) fn cleans(&mut self) {
        self.told = None;
    }

    /// Whether the script did not end though it was told to.
    pub(crate) fn is_late(&self) -> bool {
        self.told.is_some_and(|(_, since)| since.elapsed() > Duration::from(GRACE))
    }
}

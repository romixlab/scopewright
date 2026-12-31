//! The helper with rights as what a source of a module reads: it is started for what the person agreed to, and its output is
//! handed over as it comes.

use crate::Pc;
use eventfull_pipeline_api::{OPENED_BYTES_MAX, OpenedOwned};
use eventfull_pipeline_host::{OpenedStream, Opener};
use futures_channel::mpsc::{Receiver, Sender, channel};
use futures_lite::future::{block_on, poll_fn};
use futures_lite::stream::StreamExt as _;
use std::collections::VecDeque;
use std::io::Read as _;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use sw_os_traffic::{Ask, OPENER, Options, Refused, Way};

/// Pieces of the output that wait for the module. The helper waits after them, and the kernel counts what it loses then.
const PIECES_MAX: usize = 4;
/// The name of the thread that reads the output.
const READER: &str = "sw-traffic-read";

/// Opens network cards and USB buses for a module, by the helper of `pc`.
pub(crate) struct Helper(pub(crate) Arc<dyn Pc>);

impl Opener for Helper {
    fn id(&self) -> &str {
        OPENER
    }

    fn open(&self, values: &[String], options: &[u8]) -> Box<dyn OpenedStream> {
        let started = asked(values, options).and_then(|(ask, options)| {
            let command = self.0.command(&options.of(ask));
            let (program, args) = command.ok_or_else(|| self.0.way().about().to_owned())?;
            Output::of(Command::new(program).args(args), self.0.way())
        });
        Box::new(started.unwrap_or_else(Output::refused))
    }
}

/// What is asked for. `options` come from the module, so they are read as a closed form and widen nothing.
fn asked(values: &[String], options: &[u8]) -> Result<(Ask, Options), String> {
    let ask = Ask::of_values(values).map_err(|error| error.to_string())?;
    if ask.sources.is_empty() {
        return Err("No network card and no USB bus was chosen.".to_owned());
    }
    let options = Options::from_bytes(options);
    let options = options.ok_or("The module asks for a capture in a way that this version of Scopewright does not know.")?;
    Ok((ask, options))
}

/// The output of a helper.
struct Output {
    /// It reads this until its end, and ends with it.
    stdin: Option<ChildStdin>,
    /// The helper, to end one that waits for a password.
    child: Option<Arc<Mutex<Child>>>,
    pieces: Receiver<OpenedOwned>,
    ready: VecDeque<OpenedOwned>,
    is_open: bool,
    is_stopped: bool,
    is_over: bool,
}

impl Output {
    /// Starts `command`, which gets its rights by `way`.
    fn of(command: &mut Command, way: Way) -> Result<Self, String> {
        let command = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().map_err(|error| format!("The helper does not start: {error}."))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or("The helper has no output.")?;
        let child = Arc::new(Mutex::new(child));
        let (sender, pieces) = channel(PIECES_MAX);
        let reads = Arc::clone(&child);
        let reader = std::thread::Builder::new().name(READER.to_owned());
        let reader = reader.spawn(move || read((stdout, &reads), sender, way));
        reader.map_err(|error| format!("No thread is left for the capture: {error}."))?;
        Ok(Self {
            stdin,
            child: Some(child),
            pieces,
            ready: VecDeque::new(),
            is_open: false,
            is_stopped: false,
            is_over: false,
        })
    }

    /// Nothing was started, because of `why`.
    fn refused(why: String) -> Self {
        let (_, pieces) = channel(0);
        Self {
            stdin: None,
            child: None,
            pieces,
            ready: VecDeque::from([OpenedOwned::End { error: Some(why) }]),
            is_open: false,
            is_stopped: false,
            is_over: false,
        }
    }

    /// `news` as the module gets it: what comes first says that it is open, and an end after a stop is no failure.
    fn told(&mut self, news: OpenedOwned) -> OpenedOwned {
        match news {
            OpenedOwned::Bytes(_) if !self.is_open => {
                self.is_open = true;
                self.ready.push_back(news);
                OpenedOwned::Open
            }
            OpenedOwned::End { error } => {
                self.is_over = true;
                OpenedOwned::End { error: error.filter(|_| !self.is_stopped) }
            }
            news => news,
        }
    }
}

impl OpenedStream for Output {
    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<OpenedOwned> {
        if let Some(news) = self.ready.pop_front() {
            return Poll::Ready(self.told(news));
        }
        if self.is_over {
            return Poll::Pending;
        }
        match self.pieces.poll_next(cx) {
            Poll::Ready(Some(news)) => Poll::Ready(self.told(news)),
            Poll::Ready(None) => Poll::Ready(self.told(OpenedOwned::End { error: Some("The capture broke off.".to_owned()) })),
            // one that was never open has nothing to bring to its end, and a question to the person may stand for long
            Poll::Pending if self.is_stopped && !self.is_open => Poll::Ready(self.told(OpenedOwned::End { error: None })),
            Poll::Pending => Poll::Pending,
        }
    }

    fn stop(&mut self) {
        self.is_stopped = true;
        self.stdin = None;
        if !self.is_open {
            self.end_question();
        }
    }
}

impl Output {
    /// Ends a helper that did not begin: the question for a password goes with it. One that has its rights by now can't be
    /// ended so, and ends by itself, as its input is closed.
    fn end_question(&self) {
        // it is held only by the reader, once the output ended
        if let Some(mut child) = self.child.as_ref().and_then(|child| child.try_lock().ok()) {
            child.kill().ok();
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stdin = None;
        if !self.is_open {
            self.end_question();
        }
    }
}

/// Hands the output of a helper over until its end, then says how it ended.
fn read((mut stdout, child): (ChildStdout, &Mutex<Child>), mut to: Sender<OpenedOwned>, way: Way) {
    let mut buffer = vec![0; OPENED_BYTES_MAX];
    loop {
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(len) => {
                if !give(&mut to, OpenedOwned::Bytes(buffer.iter().take(len).copied().collect())) {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    // a helper that writes on finds nobody and ends
    drop(stdout);
    let ended = child.lock().unwrap_or_else(PoisonError::into_inner).wait();
    let error = match ended.map(|status| status.code()) {
        Ok(Some(code)) => Refused::of_code(code).map(|refused| why(refused, way).to_owned()),
        Ok(None) => Some("The helper was ended by the system.".to_owned()),
        Err(error) => Some(format!("Nobody knows how the helper ended: {error}.")),
    };
    give(&mut to, OpenedOwned::End { error });
}

/// Hands `news` over once there is room; whether anybody takes it.
fn give(to: &mut Sender<OpenedOwned>, news: OpenedOwned) -> bool {
    block_on(poll_fn(|cx| to.poll_ready(cx))).is_ok() && to.start_send(news).is_ok()
}

/// Why a helper that has its rights by `way` did not capture.
const fn why(refused: Refused, way: Way) -> &'static str {
    match (refused, way) {
        (Refused::Arguments, _) => "The helper does not take what it was asked for: it is of another version. An administrator updates it.",
        (Refused::Rights, Way::Asks) => "Nothing was captured, as nobody entered the password.",
        (Refused::Rights, _) => "The helper has no right to capture. An administrator installs it again, as its README describes.",
        (Refused::NoSource, _) => "A source is not there any more: it was removed or unplugged.",
        (Refused::Failed, _) => "The system ended the capture.",
    }
}

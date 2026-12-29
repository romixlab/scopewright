//! The app's own readers in the worker's process, asked as a program of the person's is (DATA-15).
//!
//! The link is that of eventfull's modules. What is the app's here: the process, its walls and its limit of memory, all of
//! `sw_process`, and what the end of it means for an import.

use super::IMPORT_MEMORY_MAX;
use super::error::{ImportError, nonsense};
#[cfg(feature = "test-support")]
use super::played::Played;
use super::wait::{Ended as Waited, Go, wait_for};
use core::ops::Deref;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll};
use core::time::Duration;
use eventfull_module_api::ShapeOwned;
use eventfull_module_host::{EndReason, Ended, OwnEnd, OwnProcess, StartError};
use eventfull_reader_api::{FileHeadOwned, ReaderModule, RecognisedOwned, RequestOwned, StepOwned, WantedOwned};
use eventfull_table_api::{JobErrorOwned, JobId};
use eventfull_table_client::ReaderProgram;
use std::io;
use std::path::Path;
use std::sync::Arc;
use sw_process::{AsyncInput, AsyncOutput, Program};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::runtime::{Builder, EnterGuard, Runtime};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Millis;

/// The argument that starts the worker's program as a module of the app's own readers.
pub const READERS_ARG: &str = "readers";

/// How long a killed process may take to be gone. It takes a moment; a system that cannot end one is not waited for.
const GONE_MAX: Millis<u32> = Millis::new(10_000);

/// The time of a call for the link, which would end the process past it: a day. The app counts the time itself, without that
/// in which it was busy or asleep.
const CALL_MAX: Duration = Duration::from_secs(24 * 60 * 60);

type Called<T> = Result<T, CallError<JobErrorOwned>>;

/// What runs the readers.
#[derive(Clone)]
pub(crate) enum Process {
    /// The worker's program.
    Program(Program),
    /// A stand-in on a thread.
    #[cfg(feature = "test-support")]
    Played(Played),
}

impl Process {
    /// Why it is gone; it is waited for a moment.
    fn why_gone(&self) -> Option<String> {
        match self {
            Self::Program(program) => program.wait_end(GONE_MAX).map(|end| end.death.to_string()),
            #[cfg(feature = "test-support")]
            Self::Played(played) => played.wait_end(GONE_MAX),
        }
    }
}

/// How the link to a process stands, as both the link and the app see it.
#[derive(Default)]
struct Seen {
    /// The process closed one of its pipes, and nobody had ended it.
    has_left: AtomicBool,
    /// It was ended from here.
    is_killed: AtomicBool,
}

impl Seen {
    /// A pipe is closed at the other end.
    fn closed(&self) {
        if !self.is_killed.load(Ordering::Acquire) {
            self.has_left.store(true, Ordering::Release);
        }
    }
}

/// The process as the link holds it.
struct Watched {
    process: Process,
    seen: Arc<Seen>,
}

impl OwnEnd for Watched {
    fn poll_ended(&self, cx: &mut Context<'_>) -> Poll<String> {
        match &self.process {
            Process::Program(program) => program.poll_ended(cx),
            #[cfg(feature = "test-support")]
            Process::Played(played) => played.poll_ended(cx),
        }
    }

    fn kill(&self) {
        self.seen.is_killed.store(true, Ordering::Release);
        match &self.process {
            Process::Program(program) => program.kill(),
            #[cfg(feature = "test-support")]
            Process::Played(played) => played.kill(),
        }
    }
}

/// The output of the process, which notes when it closes.
struct Heard {
    output: AsyncOutput,
    seen: Arc<Seen>,
}

impl AsyncRead for Heard {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, into: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = into.filled().len();
        let read = Pin::new(&mut self.output).poll_read(cx, into);
        let is_closed = match &read {
            Poll::Ready(Ok(())) => into.filled().len() == before && into.remaining() > 0,
            Poll::Ready(Err(_)) => true,
            Poll::Pending => false,
        };
        if is_closed {
            self.seen.closed();
        }
        read
    }
}

/// The input of the process, which notes when nobody reads it any more: a process that ends before it is asked anything is seen
/// here first.
struct Told {
    input: AsyncInput,
    seen: Arc<Seen>,
}

impl Told {
    fn noted<T>(&self, done: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if matches!(done, Poll::Ready(Err(_))) {
            self.seen.closed();
        }
        done
    }
}

impl AsyncWrite for Told {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        let done = Pin::new(&mut self.input).poll_write(cx, bytes);
        self.noted(done)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let done = Pin::new(&mut self.input).poll_flush(cx);
        self.noted(done)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.input).poll_shutdown(cx)
    }
}

/// Ends the process with whoever holds this, and waits until it is gone.
struct Ends {
    process: Process,
    seen: Arc<Seen>,
}

impl Ends {
    fn of(process: Process) -> Self {
        Self { process, seen: Arc::default() }
    }

    fn watched(&self) -> Watched {
        Watched { process: self.process.clone(), seen: Arc::clone(&self.seen) }
    }

    /// Why the process closed a pipe, which it does by its end; `None` when it did not, or was ended from here.
    fn why_left(&self) -> Option<ImportError> {
        let has_left = self.seen.has_left.load(Ordering::Acquire);
        has_left.then(|| {
            self.watched().kill();
            let why = self.process.why_gone().unwrap_or_else(|| "it closed its pipes and does not end".to_owned());
            ImportError::Gone { why }
        })
    }

    /// What `ended`, the end of the link, means for an import.
    fn ended(&self, ended: &Ended) -> ImportError {
        match &ended.reason {
            EndReason::OutOfTime { limit, .. } => ImportError::Hangs { after: millis(*limit) },
            EndReason::OtherOwnShape => ImportError::Refused("it is of another version than the app".to_owned()),
            _ => self.why_left().unwrap_or_else(|| nonsense(ended)),
        }
    }

    /// Why there is no link.
    fn not_started(&self, error: &StartError) -> ImportError {
        match error {
            StartError::Ended(ended) => self.ended(ended),
            StartError::Connect { cause, .. } => self.why_left().unwrap_or_else(|| nonsense(cause)),
            other => nonsense(other),
        }
    }

    /// `error` of a call. Where it is one of the process or of the link, its [cause](Error::cause) is an [ImportError].
    fn failed(&self, error: Error) -> Error {
        let ended = error.cause().and_then(|cause| cause.downcast_ref::<Ended>());
        let why = match ended {
            Some(ended) => self.ended(ended),
            // the link gave up and ends the process, which this call may hear before the end is noted
            None if self.seen.is_killed.load(Ordering::Acquire) || is_without_link(&error) => {
                self.why_left().unwrap_or_else(|| nonsense(&error))
            }
            None if is_unreadable(&error) => nonsense("its answer cannot be read"),
            None => return error,
        };
        Error::new(error.kind(), why)
    }

    /// [failed](Self::failed), for a call the readers may refuse.
    fn called<T>(&self, called: Called<T>) -> Called<T> {
        called.map_err(|error| match error.into_api() {
            Ok(refused) => CallError::Api(refused),
            Err(error) => self.failed(error).into(),
        })
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        self.watched().kill();
        // no file and no process is left of an import that is over
        self.process.why_gone();
    }
}

/// The threads of a link. Dropped, they are let go: on Windows one may wait for the output of a process that ends.
struct Threads(Option<Runtime>);

impl Drop for Threads {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// The link with its threads. Its last word to the process takes a moment, so it is said on them: whoever drops this does not
/// wait for it.
struct Link {
    readers: Option<ReaderProgram>,
    threads: Threads,
}

impl Deref for Link {
    type Target = ReaderProgram;

    fn deref(&self) -> &ReaderProgram {
        self.readers.as_ref().expect("it is there until the drop")
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let readers = self.readers.take();
        if let Some(runtime) = &self.threads.0 {
            runtime.spawn(async move { drop(readers) });
        }
    }
}

/// The app's own readers in a process that runs. Dropped, it ends the process and waits until that is gone.
pub(crate) struct Own {
    // dropped in this order: the link has nobody left to wait for
    ends: Ends,
    readers: Link,
}

impl Own {
    /// Starts `program`, the worker's, as the readers of `shape`. They have `patience` to answer the first question, and `go`
    /// is asked many times a second.
    ///
    /// # Errors
    ///
    /// Outside that the wait ended; inside [ImportError::Start], or what the process did instead of answering.
    pub(crate) fn start(
        program: &Path,
        shape: &ShapeOwned,
        patience: Millis<u32>,
        go: Go<'_>,
    ) -> Result<Result<Self, ImportError>, Waited> {
        let started = sw_process::start(program, &[READERS_ARG], IMPORT_MEMORY_MAX);
        let made = started.and_then(|(running, input, output)| Ok((Program::new(running)?, input, output)));
        match made {
            Ok((program, input, output)) => {
                let pipes = || sw_process::on_runtime(input, output);
                Self::over((Process::Program(program), pipes), shape, patience, go)
            }
            Err(error) => Ok(Err(ImportError::Start(error))),
        }
    }

    /// The readers of `process`, whose input and output `pipes` gives on the runtime it is called on.
    pub(crate) fn over(
        (process, pipes): (Process, impl FnOnce() -> io::Result<(AsyncInput, AsyncOutput)>),
        shape: &ShapeOwned,
        patience: Millis<u32>,
        go: Go<'_>,
    ) -> Result<Result<Self, ImportError>, Waited> {
        // one thread is enough: it moves bytes, and whoever waits for a call decodes nothing large
        let runtime = Builder::new_multi_thread().worker_threads(1).thread_name("reader-link").enable_all().build();
        let ends = Ends::of(process);
        let (threads, linked) = match runtime {
            Ok(runtime) => {
                let linked = Self::link(&runtime, &ends, pipes, |own| wait_for(ReaderProgram::over(own, shape), patience, go));
                (Threads(Some(runtime)), linked)
            }
            Err(error) => return Ok(Err(ImportError::Start(error))),
        };
        let started = match linked {
            Ok(started) => started?,
            Err(error) => return Ok(Err(ImportError::Start(error))),
        };
        Ok(match started {
            Ok(readers) => Ok(Self {
                ends,
                readers: Link { readers: Some(readers.with_answer_max(CALL_MAX)), threads },
            }),
            Err(error) => Err(ends.not_started(&error)),
        })
    }

    /// What `open` gives of the process of `ends`, called on `runtime`.
    fn link<T>(
        runtime: &Runtime,
        ends: &Ends,
        pipes: impl FnOnce() -> io::Result<(AsyncInput, AsyncOutput)>,
        open: impl FnOnce(OwnProcess<Heard, Told>) -> T,
    ) -> io::Result<T> {
        let _on_it = runtime.enter();
        let (input, output) = pipes()?;
        Ok(open(OwnProcess {
            name: "the readers of the app".to_owned(),
            output: Heard { output, seen: Arc::clone(&ends.seen) },
            input: Told { input, seen: Arc::clone(&ends.seen) },
            process: Box::new(ends.watched()),
        }))
    }

    /// The program, for the feed of its recordings: one link per started module.
    pub(crate) fn program(&self) -> &ReaderProgram {
        &self.readers
    }

    /// Enters the runtime of the link: a feed and its time are attached and polled inside.
    pub(crate) fn enter(&self) -> EnterGuard<'_> {
        self.readers.threads.0.as_ref().expect("it is there until the drop").enter()
    }
}

/// Whether the answer to a call came, but is none to that call.
fn is_unreadable(error: &Error) -> bool {
    let of_link = error.cause().and_then(|cause| cause.downcast_ref::<wire_weaver_client::Error>());
    matches!(of_link, Some(wire_weaver_client::Error::ShrinkWrap(_)))
}

/// Whether a call found the link closed.
fn is_without_link(error: &Error) -> bool {
    let of_link = error.cause().and_then(|cause| cause.downcast_ref::<wire_weaver_client::Error>());
    matches!(of_link, Some(wire_weaver_client::Error::Disconnected))
}

/// `time` in whole milliseconds.
fn millis(time: Duration) -> Millis<u32> {
    Millis::new(u32::try_from(time.as_millis()).unwrap_or(u32::MAX))
}

impl ReaderModule for Own {
    type Module<'a> = <ReaderProgram as ReaderModule>::Module<'a>;
    type Feed<'a> = <ReaderProgram as ReaderModule>::Feed<'a>;

    fn module(&self) -> Self::Module<'_> {
        self.readers.module()
    }

    fn feed(&self) -> Self::Feed<'_> {
        self.readers.feed()
    }

    async fn recognise(&self, cx: &CallContext, head: FileHeadOwned) -> Called<RecognisedOwned> {
        self.ends.called(self.readers.recognise(cx, head).await)
    }

    async fn begin(&self, cx: &CallContext, request: RequestOwned) -> Called<JobId> {
        self.ends.called(self.readers.begin(cx, request).await)
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Called<StepOwned> {
        self.ends.called(self.readers.take(cx, job).await)
    }

    async fn give(&self, cx: &CallContext, job: JobId, bytes: Vec<u8>) -> Called<StepOwned> {
        self.ends.called(self.readers.give(cx, job, bytes).await)
    }

    async fn read(&self, cx: &CallContext, job: JobId, wanted: WantedOwned) -> Called<StepOwned> {
        self.ends.called(self.readers.read(cx, job, wanted).await)
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        self.readers.cancel(cx, job).await.map_err(|error| self.ends.failed(error))
    }
}

#[cfg(test)]
mod tests;

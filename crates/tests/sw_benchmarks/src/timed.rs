//! A language whose runs are timed: what a script takes by itself, and each command it calls.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use sw_api_types::SessionTime;
use sw_decode_api::DecoderKind;
use sw_script::{
    Args, Call, Checked, Fault, Go, Host, HostError, Language, Limits, MadeTrack, Names, Next, Samples, Steps, StreamId, Table, Value,
};
use sw_script_api::{RunProgress, ScriptUse, TextPlace};

/// What a run took.
#[derive(Default)]
pub(crate) struct Book {
    /// The whole run.
    pub(crate) run: Duration,
    /// The calls of each command and their time in all.
    pub(crate) calls: BTreeMap<String, (usize, Duration)>,
    /// When, from the start of the run, each run of tracks was made.
    pub(crate) made: Vec<Duration>,
}

/// `inner`, whose last run of a program stands in the book.
pub(crate) struct Timed {
    inner: Arc<dyn Language>,
    book: Arc<Mutex<Book>>,
}

impl Timed {
    pub(crate) fn new(inner: Arc<dyn Language>) -> Self {
        Self { inner, book: Arc::default() }
    }

    pub(crate) fn take(&self) -> Book {
        std::mem::take(&mut *self.book.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Language for Timed {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.inner.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        let from = Instant::now();
        let host: Arc<dyn Host> = Arc::new(TimedHost { inner: host.clone(), from, book: self.book.clone() });
        let ended = self.inner.run(text, &host, limits);
        self.book.lock().unwrap_or_else(PoisonError::into_inner).run = from.elapsed();
        ended
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.inner.analyse(text, input, settings, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        self.inner.decoder(name, text, limits, go)
    }
}

/// The host of a timed run.
struct TimedHost {
    inner: Arc<dyn Host>,
    from: Instant,
    book: Arc<Mutex<Book>>,
}

impl Host for TimedHost {
    fn names(&self) -> Arc<Names> {
        self.inner.names()
    }

    fn names_again(&self) -> Arc<Names> {
        self.inner.names_again()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let from = Instant::now();
        let answer = self.inner.call(call);
        let took = from.elapsed();
        let mut book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
        if call.path.starts_with("capture.create") {
            book.made.push(from.duration_since(self.from));
        }
        let entry = book.calls.entry(call.path.clone()).or_default();
        entry.0 += 1;
        entry.1 += took;
        answer
    }

    fn open(&self, path: &str, args: &Args) -> Result<StreamId, HostError> {
        self.inner.open(path, args)
    }

    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Next, HostError> {
        self.inner.next(stream, until)
    }

    fn close(&self, stream: StreamId) {
        self.inner.close(stream);
    }

    fn now(&self) -> SessionTime {
        self.inner.now()
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        self.inner.sleep_until(at)
    }

    fn print(&self, text: &str) {
        self.inner.print(text);
    }

    fn progress(&self, progress: RunProgress) {
        self.inner.progress(progress);
    }

    fn at(&self, place: TextPlace) {
        self.inner.at(place);
    }

    fn step(&self, steps: Steps) -> Go {
        self.inner.step(steps)
    }

    fn is_held(&self) -> bool {
        self.inner.is_held()
    }

    fn lost(&self) {
        self.inner.lost();
    }

    fn ending(&self) {
        self.inner.ending();
    }
}

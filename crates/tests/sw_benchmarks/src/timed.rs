//! A language whose runs are timed: what a script takes by itself, and each command it calls.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use sw_api_types::SessionTime;
use sw_decode_api::DecoderKind;
use sw_script::{
    Args, Call, Checked, Fault, Go, Host, HostError, Language, Limits, MadeTrack, Names, Next, Samples, Steps, StreamId, Table, Value,
};
use sw_script_api::{RunProgress, ScriptUse, TextPlace};

/// What a run took.
pub(crate) struct RunTime {
    /// The line of its text that says what it makes.
    pub(crate) makes: String,
    /// When it began, from [Timed::begin] on.
    pub(crate) began: Duration,
    /// The whole run.
    pub(crate) whole: Duration,
    /// The calls of each command and their time in all.
    pub(crate) calls: BTreeMap<String, (usize, Duration)>,
}

/// `inner`, whose runs of a program stand in the book.
pub(crate) struct Timed {
    inner: Arc<dyn Language>,
    book: Mutex<(Instant, Vec<RunTime>)>,
}

impl Timed {
    pub(crate) fn new(inner: Arc<dyn Language>) -> Self {
        Self { inner, book: Mutex::new((Instant::now(), Vec::new())) }
    }

    /// Opens an empty book at this moment.
    pub(crate) fn begin(&self) {
        *locked(&self.book) = (Instant::now(), Vec::new());
    }

    /// The runs since then, by when they began.
    pub(crate) fn take(&self) -> Vec<RunTime> {
        let mut runs = std::mem::take(&mut locked(&self.book).1);
        runs.sort_by_key(|run| run.began);
        runs
    }
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Language for Timed {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.inner.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        let from = Instant::now();
        let timed = Arc::new(TimedHost { inner: host.clone(), calls: Mutex::default() });
        let host: Arc<dyn Host> = timed.clone();
        let ended = self.inner.run(text, &host, limits);
        let whole = from.elapsed();
        let calls = std::mem::take(&mut *locked(&timed.calls));
        let makes = text.lines().find(|line| line.starts_with("let parts")).unwrap_or_default().to_owned();
        let (origin, runs) = &mut *locked(&self.book);
        runs.push(RunTime { makes, began: from.duration_since(*origin), whole, calls });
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
    calls: Mutex<BTreeMap<String, (usize, Duration)>>,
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
        let mut calls = locked(&self.calls);
        let entry = calls.entry(call.path.clone()).or_default();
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

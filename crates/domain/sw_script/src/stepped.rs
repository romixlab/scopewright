//! A language whose scripts have a time of their own, for tests: it begins at 0, each wait takes one frame, and nothing waits for
//! a clock.
//!
//! What a script does at a moment then depends on no clock and no load. Its commands reach the real host, but for those the
//! test answers.

use crate::analysis::{MadeTrack, Samples};
use crate::host::{Args, Call, Go, Host, HostError, Next, Op, StreamId};
use crate::language::{Checked, Fault, Language};
use crate::limits::{Limits, Steps};
use crate::lock::locked;
use crate::names::Names;
use crate::table::Table;
use crate::value::Value;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::{SessionSpan, SessionTime};
use sw_decode_api::DecoderKind;
use sw_script_api::{RunProgress, ScriptUse, TextPlace};

/// How long a script held at its last frame waits until it looks again whether it is to stop.
const LOOK: SessionSpan = SessionSpan::new(20_000_000);
/// The commands of which only the path is kept: their arguments are long.
const LONG: &str = "capture.append";

/// What becomes of a script at its last frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtLast {
    /// It is stopped.
    Stops,
    /// It waits there until its run is stopped.
    Waits,
}

/// How the time of a script goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pacing {
    /// How long each of its waits takes, whatever it asked for.
    pub frame: SessionSpan,
    /// How long after its start the last frame is.
    pub last: SessionSpan,
    /// What becomes of it there.
    pub then: AtLast,
}

/// `inner`, whose programs run on a time of their own.
pub struct Stepped {
    inner: Arc<dyn Language>,
    pacing: Pacing,
    /// What the commands of these paths answer, which then do not reach the app.
    answers: BTreeMap<String, Value>,
    calls: Arc<Mutex<Vec<(SessionSpan, Call)>>>,
    /// Whether a script came to its last frame.
    is_last: Arc<AtomicBool>,
}

impl Stepped {
    /// `inner` with programs that go as `pacing` says; the commands of the paths in `answers` answer that alone.
    #[must_use]
    pub fn new(inner: Arc<dyn Language>, pacing: Pacing, answers: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        Self {
            inner,
            pacing,
            answers: answers.into_iter().map(|(path, answer)| (path.to_owned(), answer)).collect(),
            calls: Arc::default(),
            is_last: Arc::default(),
        }
    }

    /// The calls so far, each with the time since the start of its script. Those that append data have no arguments here.
    #[must_use]
    pub fn calls(&self) -> Vec<(SessionSpan, Call)> {
        locked(&self.calls).clone()
    }

    /// Whether a script came to its last frame: everything it does before is done.
    #[must_use]
    pub fn is_last(&self) -> bool {
        self.is_last.load(Ordering::Acquire)
    }
}

impl Language for Stepped {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.inner.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        let host: Arc<dyn Host> = Arc::new(SteppedHost {
            inner: host.clone(),
            passed: Mutex::new(SessionSpan::new(0)),
            pacing: self.pacing,
            answers: self.answers.clone(),
            calls: self.calls.clone(),
            is_last: self.is_last.clone(),
        });
        self.inner.run(text, &host, limits)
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

    fn filter(&self, text: &str, names: &dyn sw_filter::Names) -> Result<sw_filter::Filter, sw_filter::FilterError> {
        self.inner.filter(text, names)
    }
}

/// The host of one run.
struct SteppedHost {
    inner: Arc<dyn Host>,
    /// How far its time is, from the start of the session.
    passed: Mutex<SessionSpan>,
    pacing: Pacing,
    answers: BTreeMap<String, Value>,
    calls: Arc<Mutex<Vec<(SessionSpan, Call)>>>,
    is_last: Arc<AtomicBool>,
}

impl SteppedHost {
    fn passed(&self) -> SessionSpan {
        *locked(&self.passed)
    }
}

impl Host for SteppedHost {
    fn names(&self) -> Arc<Names> {
        self.inner.names()
    }

    fn names_again(&self) -> Arc<Names> {
        self.inner.names_again()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let kept = if call.path.starts_with(LONG) {
            Call { path: call.path.clone(), op: Op::Call(Args::None) }
        } else {
            call.clone()
        };
        locked(&self.calls).push((self.passed(), kept));
        match self.answers.get(&call.path) {
            Some(answer) => Ok(answer.clone()),
            None => self.inner.call(call),
        }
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
        SessionTime::new(self.passed())
    }

    fn sleep_until(&self, _at: SessionTime) -> Result<(), HostError> {
        let next = SessionSpan::new(self.passed().get().saturating_add(self.pacing.frame.get()));
        if next <= self.pacing.last {
            *locked(&self.passed) = next;
            return Ok(());
        }
        self.is_last.store(true, Ordering::Release);
        if self.pacing.then == AtLast::Waits {
            // until the script is stopped
            loop {
                self.inner.sleep(LOOK)?;
            }
        }
        Err(HostError::Stopped)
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

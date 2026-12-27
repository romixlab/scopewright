//! Runs that stand ready before their time (SCR-13), through the app's own host: what waits for the go, and what is left
//! of one that never goes.

use crate::gate::Bench;
use futures_lite::future::block_on;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, SessionId, SessionTime};
use sw_commands::Served;
use sw_decode_api::DecoderKind;
use sw_script::run::ReadyRun;
use sw_script::{
    Api, Args, AtEnd, Call, Checked, Fault, Go, Host, HostError, Language, Limits, MadeTrack, NewRun, Op, RunOf, Runs, Samples, StartError,
    Started, Steps, Table, Time, Value,
};
use sw_script_api::{SCRIPT_RUNS_MAX, ScriptId, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunStateOwned, ScriptUse};
use wire_weaver::call::BoxFuture;
use ww_si::{Index, Nanos};

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
const SESSION: SessionId = SessionId(1);
const SECOND: i64 = 1_000_000_000;

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A time that the test sets; nobody waits for one that is not there yet.
#[derive(Default)]
struct HandTime(AtomicI64);

impl HandTime {
    fn set(&self, nanos: i64) {
        self.0.store(nanos, Ordering::SeqCst);
    }
}

impl Time for HandTime {
    fn now(&self) -> SessionTime {
        at(self.0.load(Ordering::SeqCst))
    }

    fn sleep_until(&self, until: SessionTime) -> BoxFuture<'static, ()> {
        if self.now().raw() >= until.raw() {
            Box::pin(core::future::ready(()))
        } else {
            Box::pin(core::future::pending())
        }
    }
}

/// What a script does with its host.
type Does = Box<dyn FnOnce(&dyn Host) + Send>;

/// A language with one script, which does `0`.
struct One(Mutex<Option<Does>>);

impl Language for One {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        let does = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        does.expect("it runs once")(&**host);
        Ok(())
    }

    fn analyse(
        &self,
        _text: &str,
        _input: &Arc<dyn Samples>,
        _settings: &Value,
        _limits: &Limits,
        _go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        unreachable!("it is a program")
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        unreachable!("it is a program")
    }
}

/// Runs over the app's own commands, at a time the test sets.
struct Stand {
    bench: Bench,
    runs: Runs,
    time: Arc<HandTime>,
}

impl Stand {
    fn new() -> Self {
        Self { bench: Bench::new(), runs: Runs::default(), time: Arc::default() }
    }

    fn run_of(&self, does: Does) -> NewRun {
        let root = ScopewrightByPath::<Served>::new(self.bench.commands.clone().served());
        NewRun {
            of: RunOf {
                session: SESSION,
                script: ScriptId(1),
                revision: ScriptRevision(1),
                used_as: ScriptUse::Program,
                actor: ActorId(2),
                started_by: ActorId(1),
                on: ScriptRunOn::Session,
            },
            text: String::new(),
            language: Arc::new(One(Mutex::new(Some(does)))),
            api: Api::new(Arc::new(root), self.bench.commands.caller()),
            table: Arc::default(),
            time: self.time.clone(),
            limits: Limits::default(),
            at_end: AtEnd::default(),
            safe: Vec::new(),
            cleans_up: None,
            guards: None,
            pace: None,
            output_folder: None,
            keep: Box::new(()),
        }
    }

    fn ready(&self, does: Does) -> ReadyRun {
        self.runs.make_ready(self.run_of(does)).expect("a place is free")
    }

    /// Waits for the end of `run`.
    fn ended(&self, run: ScriptRunId) {
        self.bench.until(|| self.runs.status(run)?.ended);
    }

    fn lines(&self, run: ScriptRunId) -> Vec<(SessionTime, String)> {
        let page = self.runs.output(run, Index::new(0), 100).expect("the run is kept");
        page.lines.iter().map(|line| (line.at, line.text.to_string())).collect()
    }
}

/// A channel a script tells its test on.
fn told<T>() -> (SyncSender<T>, Receiver<T>) {
    sync_channel(4)
}

fn hears<T>(told: &Receiver<T>) -> T {
    told.recv_timeout(WAIT_MAX).expect("the script tells it in time")
}

fn a_call() -> Call {
    Call { path: "no.such.command".to_owned(), op: Op::Call(Args::None) }
}

#[test]
fn a_run_that_stands_ready_does_nothing_before_its_go() {
    let stand = Stand::new();
    let ((begins, begun), (reads, read)) = (told(), told());
    let ready = stand.ready(Box::new(move |host| {
        begins.send(()).expect("the test listens");
        host.print("met");
        reads.send(host.now()).expect("the test listens");
    }));
    hears(&begun);
    assert!(read.try_recv().is_err(), "it waits with its first line");
    assert!(stand.runs.list(SESSION).is_empty(), "nobody is told of it");

    stand.time.set(7 * SECOND);
    let run = ready.go().expect("it stood ready");
    assert_eq!(hears(&read), at(7 * SECOND));
    stand.ended(run);
    assert_eq!(stand.lines(run), [(at(7 * SECOND), "met".to_owned())]);
    let status = stand.runs.status(run).expect("it is listed now");
    assert_eq!((status.started, status.state), (at(7 * SECOND), ScriptRunStateOwned::Done), "it began with its go");
}

#[test]
fn a_script_that_asks_for_nothing_ends_after_its_go_too() {
    let stand = Stand::new();
    let ready = stand.ready(Box::new(|_| {}));
    stand.time.set(SECOND);
    let run = ready.go().expect("it stands ready though it is through");
    stand.ended(run);
    let status = stand.runs.status(run).expect("it is listed");
    assert_eq!((status.started, status.ended), (at(SECOND), Some(at(SECOND))));
}

#[test]
fn a_run_that_never_goes_calls_nothing_and_leaves_no_trace() {
    let stand = Stand::new();
    let ((begins, begun), (answers, answer)) = (told(), told());
    let ready = stand.ready(Box::new(move |host| {
        begins.send(()).expect("the test listens");
        let first = host.call(&a_call());
        // as a language does with an `on_end` the script gave
        host.ending();
        host.print("over");
        answers.send((first, host.call(&a_call()), host.step(Steps::new(0)))).expect("the test listens");
    }));
    hears(&begun);
    drop(ready);
    let (first, last, go) = hears(&answer);
    assert_eq!(first.err(), Some(HostError::Stopped), "the call that waited");
    assert_eq!(last.err(), Some(HostError::Stopped), "its end calls nothing either");
    assert_eq!(go, Go::End);
    assert!(block_on(stand.runs.end(|_| true)), "it ends in time");
    assert!(stand.runs.list(SESSION).is_empty());
    assert_eq!(stand.runs.starter_of(ActorId(2)), None, "it is forgotten");
}

#[test]
fn the_time_of_an_end_counts_from_the_go() {
    let stand = Stand::new();
    let ((begins, begun), (steps, step)) = (told(), told());
    let ready = stand.ready(Box::new(move |host| {
        begins.send(()).expect("the test listens");
        host.ending();
        steps.send(host.step(Steps::new(0))).expect("the test listens");
    }));
    hears(&begun);
    // longer than an `on_end` may take
    stand.time.set(3_600 * SECOND);
    let run = ready.go().expect("it stood ready");
    assert_eq!(hears(&step), Go::On);
    stand.ended(run);
}

#[test]
fn a_start_takes_the_place_of_the_one_made_ready_last() {
    let stand = Stand::new();
    let mut ready: Vec<ReadyRun> = (0..SCRIPT_RUNS_MAX).map(|_| stand.ready(Box::new(|host| host.print("met")))).collect();
    let more = stand.runs.make_ready(stand.run_of(Box::new(|_| {})));
    assert!(matches!(more, Err(StartError::Full)), "one that is not due yet takes no place: {more:?}");

    let Started(run) = stand.runs.start(stand.run_of(Box::new(|host| host.print("now")))).expect("it takes a place");
    stand.ended(run);
    let last = ready.pop().expect("they were made ready");
    assert!(!last.is_ready(), "its place is gone");
    assert_eq!(last.go(), None, "so its entry starts anew");
    assert!(ready.iter().all(ReadyRun::is_ready), "the others stand");
}

#[test]
fn no_run_goes_in_a_project_that_closes() {
    let stand = Stand::new();
    let ready = stand.ready(Box::new(|host| host.print("met")));
    let closing = stand.runs.closing(SESSION);
    assert_eq!(ready.go(), None);
    assert!(block_on(stand.runs.end(|_| true)), "it ended");
    drop(closing);
}

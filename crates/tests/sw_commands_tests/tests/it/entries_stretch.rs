//! Scripts over a span of the timeline through the gate (SCR-13): each way out of the span ends the run with its `on_end`,
//! and no two runs of one entry go on at once.

use crate::Bench;
use crate::scripts::{person, text};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, SessionTime, TimeRange};
use sw_decode_api::DecoderKind;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeTrack, Samples, Steps, Table, Value};
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryStateOwned, ScriptUse, Scripts as _,
};
use sw_session_api::{Project as _, Session as _};
use sw_settings::ScriptsSettings;
use sw_view_api::{PlayCourse, PlayTold, View as _};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// A time inside the span of the tests, 2 to 4 s, and one past it.
const INSIDE: i64 = 2_500;
const PAST: i64 = 6_000;

/// A language whose every script runs until it is stopped, and then through its `on_end`.
#[derive(Default)]
pub(crate) struct Stays {
    /// How many run now, and the most that did at once.
    running: Mutex<(usize, usize)>,
    started: AtomicUsize,
    /// How many went through their `on_end`.
    ended: AtomicUsize,
    /// Holds each `on_end` while it is set.
    is_held: AtomicBool,
}

impl Stays {
    fn started(&self) -> usize {
        self.started.load(Ordering::Acquire)
    }

    fn ended(&self) -> usize {
        self.ended.load(Ordering::Acquire)
    }

    fn most_at_once(&self) -> usize {
        self.running.lock().expect("no test panicked").1
    }
}

impl Language for Stays {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        {
            let mut running = self.running.lock().expect("no test panicked");
            running.0 += 1;
            running.1 = running.1.max(running.0);
        }
        self.started.fetch_add(1, Ordering::AcqRel);
        let from = Instant::now();
        while host.step(Steps::new(1)) == Go::On && from.elapsed() < WAIT_MAX {
            std::thread::sleep(Duration::from_millis(1));
        }
        host.ending();
        while self.is_held.load(Ordering::Acquire) && from.elapsed() < WAIT_MAX {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.running.lock().expect("no test panicked").0 -= 1;
        self.ended.fetch_add(1, Ordering::AcqRel);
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
        Ok(Vec::new())
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        let message = "the tests have no decoder".to_owned();
        Err(Fault { kind: FaultKind::Script, at: None, message })
    }
}

fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

/// A bench with one script over 2 to 4 s, which the person agreed to.
struct Over {
    bench: Bench,
    language: Arc<Stays>,
    entry: EntryRef,
}

impl Over {
    async fn new() -> Self {
        let bench = Bench::new();
        let language = Arc::new(Stays::default());
        bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
        let cx = Bench::person();
        let script = person(&bench).program("stays").await;
        let new = NewEntryOwned {
            place: EntryPlace::Stretch(TimeRange { start: ms(2_000), end: ms(4_000) }),
            script,
            when: EntryWhen {
                runs: EntryRuns::InPlay,
                ways: EntryWays::Forwards,
                passes: EntryPasses::Each,
            },
            settings: text(""),
        };
        let entry = {
            let scripts = bench.served.scripts();
            let entry = scripts.entries().put(&cx, new).await.expect("put");
            let list = scripts.entries().check(&cx).await.expect("read").list;
            scripts.entries().agree(&cx, list).await.expect("agreed");
            entry
        };
        Self { bench, language, entry }
    }

    async fn tells(&self, told: PlayTold) {
        self.bench.served.view().set_play(&Bench::person(), told).await.expect("the window tells it");
    }

    /// The person's window tells that it plays from `at`, in milliseconds, since now.
    async fn plays(&self, at: i64) {
        let course = PlayCourse {
            at: ms(at),
            when: self.bench.commands.now(),
            speed: 1,
            looped: None,
            until: None,
            asked_by: None,
        };
        self.tells(PlayTold::Playing(course)).await;
    }

    fn state(&self) -> ScriptEntryStateOwned {
        self.bench.commands.script_entries().entries.first().expect("on the timeline").state.clone()
    }

    /// Waits until `is_so`.
    async fn until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let from = Instant::now();
        while !is_so(self) {
            assert!(from.elapsed() < WAIT_MAX, "in time: {what}");
            // a run has a thread of its own, and the clock of the test stands but for this
            std::thread::sleep(Duration::from_millis(1));
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// Plays into the span and waits until its script runs.
    async fn enters(&self) {
        let before = self.language.started();
        self.plays(INSIDE).await;
        self.until("it started", |over| over.language.started() == before + 1).await;
        self.until("it is said to run", |over| matches!(over.state(), ScriptEntryStateOwned::Running(_)))
            .await;
    }

    /// Plays past the span and waits until the lane says that the run ends.
    async fn leaves(&self) {
        self.plays(PAST).await;
        self.until("it is ending", |over| matches!(over.state(), ScriptEntryStateOwned::Ending(_))).await;
    }
}

/// A way out of a span.
#[derive(Clone, Copy, Debug)]
enum Out {
    Edge,
    Jump,
    SwitchOff,
    StopAll,
    Remove,
}

#[tokio::test(start_paused = true)]
async fn each_way_out_of_a_span_runs_the_end_of_its_script_once() {
    for out in [Out::Edge, Out::Jump, Out::SwitchOff, Out::StopAll, Out::Remove] {
        let over = Over::new().await;
        over.enters().await;
        let cx = Bench::person();
        let scripts = over.bench.served.scripts();
        let entries = scripts.entries();
        match out {
            Out::Edge => tokio::time::sleep(Duration::from_millis(1_600)).await,
            Out::Jump => over.plays(PAST).await,
            Out::SwitchOff => entries.switch(&cx, false).await.expect("switched off"),
            Out::StopAll => entries.stop_all(&cx).await.expect("stopped"),
            Out::Remove => {
                let one = MaxLen::new(vec![over.entry]).expect("one");
                entries.remove(&cx, one).await.expect("removed");
            }
        }
        over.until("its end ran", |over| over.language.ended() == 1).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!((over.language.started(), over.language.ended()), (1, 1), "{out:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn closing_the_project_runs_the_end_of_a_script_over_a_span() {
    let over = Over::new().await;
    over.enters().await;
    // the entry is an unsaved change, which a plain close refuses
    let session = over.bench.served.session();
    session.project().discard_and_close(&Bench::person()).await.expect("closed");
    over.until("its end ran", |over| over.language.ended() == 1).await;
    assert_eq!(over.language.started(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_pause_leaves_no_span() {
    let over = Over::new().await;
    over.enters().await;
    over.tells(PlayTold::Paused).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(matches!(over.state(), ScriptEntryStateOwned::Running(_)), "{:?}", over.state());
    over.plays(INSIDE).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((over.language.started(), over.language.ended()), (1, 0), "it is the same run");
    over.plays(PAST).await;
    over.until("its end ran", |over| over.language.ended() == 1).await;
}

#[tokio::test(start_paused = true)]
async fn play_that_comes_back_waits_for_the_end_of_the_run_before() {
    let over = Over::new().await;
    over.language.is_held.store(true, Ordering::Release);
    over.enters().await;
    over.leaves().await;
    over.plays(INSIDE).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(over.language.started(), 1, "the end of the first still runs");
    over.language.is_held.store(false, Ordering::Release);
    over.until("it started again", |over| over.language.started() == 2).await;
    over.plays(PAST).await;
    over.until("both ended", |over| over.language.ended() == 2).await;
    assert_eq!(over.language.most_at_once(), 1);
}

#[tokio::test(start_paused = true)]
async fn play_that_comes_back_and_leaves_again_starts_nothing() {
    let over = Over::new().await;
    over.language.is_held.store(true, Ordering::Release);
    over.enters().await;
    over.leaves().await;
    over.plays(INSIDE).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    over.plays(PAST).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    over.language.is_held.store(false, Ordering::Release);
    over.until("its end ran", |over| over.language.ended() == 1).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(over.language.started(), 1);
}

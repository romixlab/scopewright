//! A bench run through the gate (SCR-13): each script of a span at its distance, while a new recording is made, and each
//! way such a run ends.
//!
//! The scripts run on threads of their own, so the clock of a test stands but for what the test moves: see [still].

use crate::Bench;
use crate::newcomer::replaces_the_agent;
use crate::scripts::{agent, person, text};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{Effects, EntryRef, SessionTime, TimeRange};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_decode_api::DecoderKind;
use sw_fake_device::FakePortwright;
use sw_script::{
    Args, Call, Checked, Fault, FaultKind, Go, Host, HostError, Language, Limits, MadeTrack, Named, Op, Samples, Steps, Table, Value,
};
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    BenchReportOwned, BenchStateOwned, EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned,
    ScriptEntryStateOwned, ScriptUse, Scripts as _, TextPlace,
};
use sw_session_api::{Session as _, Tapes as _, Threads as _, UserItemKindOwned};
use sw_settings::ScriptsSettings;
use sw_view_api::{PlayCourse, PlayTold, View as _};
use tokio::runtime::Handle;
use wire_weaver::call::CallError;
use ww_quantity::parse_quantity;
use ww_self::{ApiItemKindOwned, ApiLevelLocationOwned};
use ww_si::{Millis, Nanos};

/// How long a test waits for what threads do; it decides no outcome.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// From the start of the recording to the start of the span.
const LEAD: Duration = Duration::from_millis(200);
/// How late a step may be.
const LATE_MAX: Millis<u32> = Millis::new(20);
/// The command of a line `cycle`.
const CYCLE_PATH: &str = "devices.pw0.plug.vbus_cycle";

/// A language of the tests' own: `cycle N` switches the plug off for N ms, `hold` waits until it is stopped, `fail` is an
/// error, `note` calls nothing on a device. Each script has an `on_end`.
struct Bends {
    /// The clock of the test's runtime, which a call waits by.
    runtime: Handle,
    seen: Mutex<Seen>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    /// How many scripts were let go.
    began: usize,
    /// How often an `on_end` ran.
    ended: usize,
}

impl Bends {
    fn seen(&self) -> Seen {
        *self.seen.lock().expect("no test panicked")
    }

    fn lines(text: &str, host: &Arc<dyn Host>) -> Result<(), Fault> {
        let fault = |kind, message: String| Fault { kind, at: None, message };
        for line in text.lines() {
            let (what, off) = line.split_once(' ').unwrap_or((line, ""));
            match what {
                "cycle" => {
                    let off = parse_quantity(&format!("{off} ms"), None).expect("a time");
                    let op = Op::Call(Args::Positional(vec![Value::quantity(off)]));
                    host.call(&Call { path: CYCLE_PATH.to_owned(), op }).map_err(|error| {
                        let kind = if error == HostError::Stopped {
                            FaultKind::Stopped
                        } else {
                            FaultKind::Script
                        };
                        fault(kind, error.to_string())
                    })?;
                }
                "hold" => {
                    while host.step(Steps::new(1)) == Go::On {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    return Err(fault(FaultKind::Stopped, "stopped".to_owned()));
                }
                "fail" => return Err(fault(FaultKind::Script, "no such level".to_owned())),
                _ => {}
            }
        }
        Ok(())
    }
}

impl Language for Bends {
    fn check(&self, text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        let call = |(line, text): (u32, &str)| {
            // one that holds or fails names the device as well, so that the run takes it for a step
            (text != "note").then(|| Named {
                at: TextPlace { line, column: 1 },
                path: Some(CYCLE_PATH.to_owned()),
                effects: Effects::ACTUATE,
            })
        };
        Checked {
            calls: (1..).zip(text.lines()).filter_map(call).collect(),
            has_on_end: true,
            ..Checked::default()
        }
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        let _clock = self.runtime.enter();
        // one that stands ready for its time began nothing: it waits here for its go
        host.now();
        if host.step(Steps::new(1)) == Go::End {
            return Err(Fault {
                kind: FaultKind::Stopped,
                at: None,
                message: "stopped".to_owned(),
            });
        }
        self.seen.lock().expect("no test panicked").began += 1;
        let ran = Self::lines(text, host);
        host.ending();
        self.seen.lock().expect("no test panicked").ended += 1;
        ran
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

/// While the answer lives the paused clock moves only as the test says: tokio does not run ahead to the next timer while a
/// blocking task goes on.
fn still() -> Sender<()> {
    let (held, until) = channel();
    // it ends once the sender is dropped
    tokio::task::spawn_blocking(move || until.recv().ok());
    held
}

/// A bench with entries on its timeline.
struct Timeline {
    bench: Bench,
    language: Arc<Bends>,
    /// Dropped with the test, so that its runtime can end.
    _still: Sender<()>,
}

fn at(millis: i64) -> SessionTime {
    SessionTime::new(Nanos::new(millis * 1_000_000))
}

/// The span the tests run, from 1 s to 2 s.
fn span() -> TimeRange {
    TimeRange { start: at(1_000), end: at(2_000) }
}

impl Timeline {
    /// A timeline with a script for each of `scripts`, so many milliseconds after the start of [span]; the person agreed to
    /// all.
    async fn with(scripts: &[(i64, &str)]) -> Self {
        let made = Self::on(Bench::new());
        for (after, holds) in scripts {
            made.put(EntryPlace::Moment(at(1_000 + after)), holds).await;
        }
        made.agree().await;
        made
    }

    fn on(bench: Bench) -> Self {
        let language = Arc::new(Bends { runtime: Handle::current(), seen: Mutex::default() });
        bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
        Self { bench, language, _still: still() }
    }

    /// Puts a script that holds `holds` at `place`; it is named after its text.
    async fn put(&self, place: EntryPlace, holds: &str) -> EntryRef {
        let script = person(&self.bench).create(holds, ScriptUse::Program, holds).await;
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        };
        let new = NewEntryOwned { place, script, when, settings: text("") };
        self.bench.served.scripts().entries().put(&Bench::person(), new).await.expect("put")
    }

    async fn agree(&self) {
        let (cx, scripts) = (Bench::person(), self.bench.served.scripts());
        let list = scripts.entries().check(&cx).await.expect("read").list;
        scripts.entries().agree(&cx, list).await.expect("agreed");
    }

    async fn start(&self) -> Result<(), CallError<EntriesError>> {
        self.bench.served.scripts().entries().bench(&Bench::person(), span(), LATE_MAX).await
    }

    /// Why the run does not start; nothing was sent then.
    async fn refusal(&self) -> EntriesError {
        let refused = self.start().await;
        assert_eq!((self.language.seen(), self.offs()), (Seen::default(), Vec::new()), "nothing is sent");
        match refused {
            Err(CallError::Api(error)) => error,
            other => panic!("a refusal: {other:?}"),
        }
    }

    async fn report(&self) -> Option<BenchReportOwned> {
        self.bench.served.scripts().entries().bench_report(&Bench::person()).await.expect("readable")
    }

    async fn now(&self) -> BenchReportOwned {
        self.report().await.expect("a run was asked for")
    }

    /// Lets the tasks and threads go on, the clock standing, until `is_so`.
    async fn until(&self, what: &str, is_so: impl Fn(&BenchReportOwned, Seen) -> bool) {
        let from = Instant::now();
        loop {
            let report = self.now().await;
            if is_so(&report, self.language.seen()) {
                return;
            }
            assert!(from.elapsed() < WAIT_MAX, "{what}: {report:?}, {:?}", self.language.seen());
            std::thread::sleep(Duration::from_millis(1));
            tokio::task::yield_now().await;
        }
    }

    /// Moves the clock by `by` and waits until `began` scripts began in all.
    async fn step(&self, by: Duration, began: usize) {
        tokio::time::advance(by).await;
        self.until("the step is sent", |report, seen| {
            let sent = report.steps.iter().filter(|step| step.late.is_some()).count();
            seen.began >= began && sent > 0
        })
        .await;
    }

    /// Waits until a question to the person is open.
    async fn asked(&self) {
        let from = Instant::now();
        let filter = ApprovalFilter { actor: None, pending: true };
        while self
            .bench
            .served
            .actors()
            .approvals(&Bench::person(), filter.clone())
            .await
            .expect("readable")
            .is_empty()
        {
            assert!(from.elapsed() < WAIT_MAX, "the script's command asks");
            std::thread::sleep(Duration::from_millis(1));
            tokio::task::yield_now().await;
        }
    }

    /// Moves the clock on until the run is over; how it went.
    async fn over(&self) -> BenchReportOwned {
        let from = Instant::now();
        loop {
            let report = self.now().await;
            if report.state != BenchStateOwned::Running {
                return report;
            }
            assert!(from.elapsed() < WAIT_MAX, "it ends in time: {report:?}");
            tokio::time::advance(Duration::from_millis(100)).await;
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// For how long the plug was switched off, by each command that reached the device.
    fn offs(&self) -> Vec<u32> {
        self.bench.device.cycles().iter().map(|cycle| cycle.off.get()).collect()
    }

    /// The names and times of the markers, by time.
    async fn markers(&self) -> Vec<(String, SessionTime)> {
        let session = self.bench.served.session();
        let page = session.threads().user_items(&Bench::person(), None, 50).await.expect("readable");
        let named = page.items.iter().filter_map(|item| match &item.what {
            UserItemKindOwned::Marker { name, .. } => Some((name.to_string(), item.range?.start)),
            _ => None,
        });
        let mut all: Vec<_> = named.collect();
        all.sort_by_key(|(_, at)| at.raw());
        all
    }
}

fn is_records(timeline: &Timeline) -> bool {
    timeline.bench.commands.records()
}

#[tokio::test(start_paused = true)]
async fn two_runs_send_the_same_and_mark_each_step() {
    let timeline = Timeline::with(&[(50, "cycle 200"), (0, "cycle 100"), (300, "cycle 300"), (400, "note")]).await;
    let mut zeros = Vec::new();
    for round in 0..2 {
        timeline.start().await.expect("it starts");
        assert!(is_records(&timeline), "the recording goes on before the first step");
        zeros.push(at(200).raw() + timeline.bench.commands.now().raw());
        for (n, after) in [LEAD, Duration::from_millis(50), Duration::from_millis(250)].into_iter().enumerate() {
            timeline.step(after, round * 3 + n + 1).await;
            timeline.until("its script ends", |_, seen| seen.ended > round * 3 + n).await;
        }
        let report = timeline.over().await;
        assert_eq!(report.state, BenchStateOwned::Passed);
        assert!(!is_records(&timeline), "the recording ends after the last step");
        let steps: Vec<_> = report.steps.iter().map(|step| (step.name.as_str(), step.planned.get(), step.late)).collect();
        let on_time = Some(Nanos::new(0));
        assert_eq!(
            steps,
            [
                ("cycle 100", 0, on_time),
                ("cycle 200", 50_000_000, on_time),
                ("cycle 300", 300_000_000, on_time)
            ]
        );
        assert!(report.steps.iter().all(|step| matches!(step.state, ScriptEntryStateOwned::Ran(_))), "{report:?}");
    }
    assert_eq!(timeline.offs(), [100, 200, 300, 100, 200, 300]);
    let tapes = timeline.bench.served.session().tapes().list(&Bench::person()).await.expect("readable");
    assert_eq!(tapes.len(), 2, "each run has a tape of its own");

    // the markers come after the end
    let from = Instant::now();
    while timeline.markers().await.len() < 6 {
        assert!(from.elapsed() < WAIT_MAX, "a marker for each step: {:?}", timeline.markers().await);
        tokio::task::yield_now().await;
    }
    let found: Vec<_> = timeline.markers().await.into_iter().map(|(name, at)| (name[..9].to_owned(), at.raw())).collect();
    let expected = zeros.iter().flat_map(|zero| {
        [("cycle 100", 0), ("cycle 200", 50_000_000), ("cycle 300", 300_000_000)].map(|(name, after)| (name.to_owned(), zero + after))
    });
    assert_eq!(found, expected.collect::<Vec<_>>(), "each at its real start");
}

/// What ends a run whose first script holds and whose second is due 50 ms after it.
#[derive(Clone, Copy, Debug)]
enum Way {
    Late,
    Unplugged,
    Stopped,
    RecordingEnded,
    ScriptFailed,
}

#[tokio::test(start_paused = true)]
async fn each_way_out_sends_no_more_and_runs_the_on_end() {
    for way in [Way::Late, Way::Unplugged, Way::Stopped, Way::RecordingEnded, Way::ScriptFailed] {
        let second = if matches!(way, Way::ScriptFailed) { "fail" } else { "cycle 200" };
        let timeline = Timeline::with(&[(0, "hold"), (50, second), (500, "cycle 300")]).await;
        let (cx, served) = (Bench::person(), &timeline.bench.served);
        timeline.start().await.expect("it starts");
        timeline.step(LEAD, 1).await;
        assert_eq!(timeline.language.seen().ended, 0, "{way:?}: the first one holds");
        match way {
            // 21 ms after its time
            Way::Late => tokio::time::advance(Duration::from_millis(71)).await,
            Way::Unplugged => timeline.bench.commands.unmount("pw0"),
            Way::Stopped => served.scripts().entries().stop_all(&cx).await.expect("stopped"),
            Way::RecordingEnded => drop(served.capture().stop(&cx, None).await.expect("it ends")),
            Way::ScriptFailed => timeline.step(Duration::from_millis(50), 2).await,
        }
        let report = timeline.over().await;
        let is_told = match way {
            Way::Late => report.state == BenchStateOwned::Late { entry: report.steps[1].entry },
            Way::Stopped => report.state == BenchStateOwned::Stopped,
            Way::Unplugged => matches!(&report.state, BenchStateOwned::Failed { why } if why.contains("pw0")),
            Way::RecordingEnded => matches!(&report.state, BenchStateOwned::Failed { why } if why.contains("recording")),
            Way::ScriptFailed => matches!(&report.state, BenchStateOwned::Failed { why } if why.contains("no such level")),
        };
        assert!(is_told, "{way:?}: {report:?}");
        let seen = timeline.language.seen();
        assert_eq!(seen.began, seen.ended, "{way:?}: each `on_end` ran");
        assert_eq!(report.steps[2].late, None, "{way:?}: the rest is not sent");
        assert_eq!(timeline.offs(), Vec::<u32>::new(), "{way:?}");
        assert!(!is_records(&timeline), "{way:?}: the recording ends with the run");
        // nothing comes later
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(timeline.language.seen(), seen, "{way:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_stretch_is_left_at_its_end_and_the_run_passes() {
    let timeline = Timeline::with(&[(100, "cycle 200")]).await;
    let stretch = TimeRange { start: at(1_000), end: at(1_060) };
    timeline.put(EntryPlace::Stretch(stretch), "hold").await;
    timeline.agree().await;
    timeline.start().await.expect("it starts");
    timeline.step(LEAD, 1).await;
    assert_eq!(timeline.language.seen().ended, 0, "it goes on within the stretch");
    tokio::time::advance(Duration::from_millis(60)).await;
    timeline.until("its script is stopped", |_, seen| seen.ended == 1).await;
    timeline.step(Duration::from_millis(40), 2).await;
    let report = timeline.over().await;
    assert_eq!((report.state, timeline.offs()), (BenchStateOwned::Passed, vec![200]));
}

#[tokio::test(start_paused = true)]
async fn what_cannot_run_is_refused_before_anything_is_sent() {
    let nothing = Timeline::with(&[(0, "note"), (1_000, "cycle 100")]).await;
    assert_eq!(nothing.refusal().await, EntriesError::NoSpan, "one calls no device, the other is after the span");
    assert_eq!(nothing.report().await, None);

    let unseen = Timeline::with(&[(0, "cycle 100")]).await;
    unseen.put(EntryPlace::Moment(at(1_100)), "cycle 200").await;
    assert_eq!(unseen.refusal().await, EntriesError::Unseen, "the person agreed to one of them");

    let unplugged = Timeline::with(&[(0, "cycle 100")]).await;
    unplugged.bench.commands.unmount("pw0");
    assert_eq!(unplugged.refusal().await, EntriesError::NoDevice);

    let recording = Timeline::with(&[(0, "cycle 100")]).await;
    let spec = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    recording.bench.served.capture().record(&Bench::person(), spec).await.expect("it records");
    assert_eq!(recording.refusal().await, EntriesError::AlreadyRecords);
    assert!(is_records(&recording), "that recording goes on");
}

#[tokio::test(start_paused = true)]
async fn a_recording_that_does_not_start_sends_nothing() {
    let bench = Bench::new();
    // the same device without a stream, at its root or below: there is nothing to record
    let mute = FakePortwright::with_model(|model| {
        let below = model.traits.iter_mut().filter_map(|level| match level {
            ApiLevelLocationOwned::InLine { level, .. } => Some(level),
            _ => None,
        });
        for level in below.chain([&mut model.root]) {
            level
                .items
                .retain(|item| !matches!(item.kind, ApiItemKindOwned::Stream { .. } | ApiItemKindOwned::StreamFn { .. }));
        }
    });
    bench.commands.unmount("pw0");
    bench.commands.mount("pw0", Arc::new(mute)).expect("pw0 is free");
    let timeline = Timeline::on(bench);
    timeline.put(EntryPlace::Moment(at(1_000)), "cycle 100").await;
    timeline.agree().await;
    timeline.start().await.expect_err("nothing records");
    let report = timeline.now().await;
    assert!(matches!(report.state, BenchStateOwned::Failed { .. }), "{report:?}");
    assert_eq!((report.run, report.steps[0].late), (None, None));
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!((timeline.language.seen(), timeline.offs()), (Seen::default(), Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn one_run_at_a_time_and_play_starts_nothing_meanwhile() {
    let timeline = Timeline::with(&[(0, "hold"), (500, "cycle 100")]).await;
    timeline.start().await.expect("it starts");
    let again = timeline.start().await;
    assert!(matches!(again, Err(CallError::Api(EntriesError::BenchRuns))), "{again:?}");
    timeline.step(LEAD, 1).await;
    // play goes over the second entry at once
    let course = PlayCourse {
        at: at(1_490),
        when: timeline.bench.commands.now(),
        speed: 1,
        looped: None,
        until: None,
        asked_by: None,
    };
    let told = timeline.bench.served.view().set_play(&Bench::person(), PlayTold::Playing(course)).await;
    told.expect("the window tells it");
    for _ in 0..10 {
        tokio::time::advance(Duration::from_millis(10)).await;
        tokio::task::yield_now().await;
    }
    assert_eq!(timeline.language.seen().began, 1, "play is past the entry and started none");
    timeline.bench.served.scripts().entries().stop_all(&Bench::person()).await.expect("stopped");
    assert_eq!(timeline.over().await.state, BenchStateOwned::Stopped);
    assert_eq!(timeline.offs(), Vec::<u32>::new());
}

/// The agent puts a script that cycles the plug and has the span run, which the person lets it.
async fn agent_starts(timeline: &Timeline) {
    let script = agent(&timeline.bench).program("cycle 100").await;
    let when = EntryWhen {
        runs: EntryRuns::InPlay,
        ways: EntryWays::Forwards,
        passes: EntryPasses::Each,
    };
    let new = NewEntryOwned {
        place: EntryPlace::Moment(at(1_000)),
        script,
        when,
        settings: text(""),
    };
    let served = Arc::clone(&timeline.bench.served);
    served.scripts().entries().put(&Bench::agent(), new).await.expect("put");
    let asks = tokio::spawn(async move { served.scripts().entries().bench(&Bench::agent(), span(), LATE_MAX).await });
    let pending = timeline.bench.pending().await;
    assert_eq!(pending[0].path.as_str(), "scripts.entries.bench");
    assert!(!is_records(timeline), "nothing goes on before the answer");
    timeline.bench.approve_next().await;
    asks.await.expect("the task ends").expect("it starts");
}

#[tokio::test(start_paused = true)]
async fn an_agents_run_asks_the_person_first() {
    let timeline = Timeline::with(&[]).await;
    agent_starts(&timeline).await;
    timeline.step(LEAD, 1).await;
    // its script's command is asked for as any of the agent's; the script runs on a thread of its own
    timeline.asked().await;
    assert_eq!(timeline.bench.pending().await[0].path.as_str(), CYCLE_PATH);
    assert_eq!(timeline.offs(), Vec::<u32>::new());
    timeline.bench.served.scripts().entries().stop_all(&Bench::person()).await.expect("stopped");
    assert_eq!(timeline.over().await.state, BenchStateOwned::Stopped);
}

#[tokio::test(start_paused = true)]
async fn a_run_goes_on_for_nobody_who_gets_the_connection_of_its_caller() {
    let timeline = Timeline::with(&[]).await;
    agent_starts(&timeline).await;
    replaces_the_agent(&timeline.bench);
    let report = timeline.over().await;
    let BenchStateOwned::Failed { why } = &report.state else {
        panic!("it ends with its caller: {report:?}")
    };
    assert!(why.as_str().contains("is gone"), "{why:?}");
    assert_eq!((timeline.language.seen(), timeline.offs()), (Seen::default(), Vec::new()), "nothing is sent");
}

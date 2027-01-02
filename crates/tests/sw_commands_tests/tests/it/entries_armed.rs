//! Entries whose scripts a recording starts (SCR-13): when they start and end, how often they may act, and the notices
//! they show.

use crate::Bench;
use crate::changes::Follower;
use crate::newcomer::replaces_the_agent;
use crate::project::at;
use crate::reads::span;
use crate::record::{of_pw0, record, recorded};
use crate::scripts::{Lines, agent, person, text};
use serde_json::{Value as Json, json};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, LimitError, SessionTime};
use sw_capture_api::{Capture as _, CaptureState};
use sw_decode_api::DecoderKind;
use sw_script::decimal::{Decimal, NANO};
use sw_script::{
    Args, Call, Checked, Fault, FaultKind, Go, Host, HostError, Language, Limits, MadeTrack, Op, Samples, Steps, Table, Value,
};
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, SCRIPT_RUNS_MAX, ScriptEntryInfoOwned, ScriptEntryStateOwned,
    ScriptRunId, ScriptUse, Scripts as _,
};
use sw_session_api::{ChangeKind, Project as _, Session as _, SessionError, Threads as _, UserItemKindOwned};
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Nanos;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// The stream the tests record.
const CONSOLE: &str = "console[0].received";
/// What the scripts of the tests call: a person agrees to these.
const TRIGGER: &str = "act scripts.entries.fire\nact view.mark\nact capture.stop\nact session.notify";

/// What a script answers to a call a test had it make.
type Answer = Result<Value, HostError>;
/// A call for a script to make, and where its answer goes.
type Order = (Call, SyncSender<Answer>);

/// A language whose scripts make the calls a test tells them, one after the other, until they are stopped. A check reads
/// a text as [Lines] does.
struct Told {
    lines: Lines,
    /// The test's runtime, which a wait of a call needs.
    runtime: tokio::runtime::Handle,
    /// The scripts that run, in the order they began.
    runs: Mutex<Vec<SyncSender<Order>>>,
}

impl Told {
    fn next(host: &Arc<dyn Host>, orders: &Receiver<Order>) -> Result<(), Fault> {
        let stopped = || Fault {
            kind: FaultKind::Stopped,
            at: None,
            message: "stopped".to_owned(),
        };
        while host.step(Steps::new(1)) == Go::On {
            match orders.recv_timeout(Duration::from_millis(1)) {
                Ok((call, answer)) => {
                    let said = host.call(&call);
                    let is_stopped = said == Err(HostError::Stopped);
                    // a test that failed waits for no answer
                    answer.send(said).ok();
                    if is_stopped {
                        return Err(stopped());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
        Err(stopped())
    }

    fn count(&self) -> usize {
        self.runs.lock().expect("no test panicked").len()
    }

    /// Has the script that began as number `nth` call `path` with `args`, and waits for the answer.
    async fn calls(&self, nth: usize, path: &str, args: Json) -> Answer {
        let Value::Map(args) = Value::from_json(args) else {
            panic!("the arguments by name")
        };
        let call = Call { path: path.to_owned(), op: Op::Call(Args::Named(args)) };
        let (answer, answered) = sync_channel(1);
        self.runs.lock().expect("no test panicked")[nth].send((call, answer)).expect("the script runs");
        let from = Instant::now();
        loop {
            if let Ok(said) = answered.try_recv() {
                return said;
            }
            turn(from).await;
        }
    }

    /// Whether the script that began as number `nth` may act now.
    async fn fires(&self, nth: usize) -> bool {
        self.calls(nth, "scripts.entries.fire", json!({})).await.expect("it is armed") == Value::Flag(true)
    }

    /// The next item of `track` from `after` on, which has to be there within 1 s.
    async fn item(&self, track: &Json, after: &Json) -> Json {
        let wait = json!({
            "tracks": [track],
            "filter": { "types": [], "text": null, "field": null },
            "after": after,
            "at_most": "1000 ms",
            "detail": "Line",
        });
        let waited = self.calls(0, "capture.wait_item", json!({ "wait": wait })).await.expect("it waits").to_json();
        waited.get("Item").unwrap_or_else(|| panic!("an item: {waited}")).clone()
    }

    /// The track of [CONSOLE], as a script names it.
    async fn console(&self) -> Json {
        let every = json!({ "filter": { "tape": null, "source": null, "name": null }, "after": null, "limit": 100 });
        let page = self.calls(0, "capture.tracks", every).await.expect("readable").to_json();
        let tracks = page["tracks"].as_array().expect("a list");
        let track = tracks.iter().find(|track| track["source"]["path"] == CONSOLE);
        track.expect("the stream has a track")["track"].clone()
    }
}

impl Language for Told {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.lines.check(text, used_as, table)
    }

    fn run(&self, _text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        let _entered = self.runtime.enter();
        let (order, orders) = sync_channel(1);
        self.runs.lock().expect("no test panicked").push(order);
        Self::next(host, &orders)
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.lines.analyse(text, input, settings, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        self.lines.decoder(name, text, limits, go)
    }
}

/// Lets the threads of the scripts and the work of the bench go on; the clock of the test stands but for this.
async fn turn(from: Instant) {
    assert!(from.elapsed() < WAIT_MAX, "it comes in time");
    std::thread::sleep(Duration::from_millis(1));
    tokio::time::sleep(Duration::from_millis(1)).await;
}

fn told(bench: &Bench) -> Arc<Told> {
    let language = Arc::new(Told {
        lines: Lines::default(),
        runtime: tokio::runtime::Handle::current(),
        runs: Mutex::default(),
    });
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    language
}

/// Puts an entry for a new script that a recording starts, with `settings`.
async fn put(bench: &Bench, settings: &str) -> EntryRef {
    // no two scripts of a project have one name
    let name = format!("trigger {}", entries(bench).len());
    let script = person(bench).create(&name, ScriptUse::Program, TRIGGER).await;
    let entry = NewEntryOwned {
        place: EntryPlace::Moment(span(0, 1).start),
        script,
        when: EntryWhen {
            runs: EntryRuns::WhileRecording,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        },
        settings: text(settings),
    };
    bench.served.scripts().entries().put(&Bench::person(), entry).await.expect("put")
}

/// Has the person agree to what the entries do now.
async fn agree(bench: &Bench) {
    let (cx, scripts) = (Bench::person(), bench.served.scripts());
    let report = scripts.entries().check(&cx).await.expect("read");
    scripts.entries().agree(&cx, report.list).await.expect("agreed");
}

fn entries(bench: &Bench) -> Vec<ScriptEntryInfoOwned> {
    bench.commands.script_entries().entries.into_inner()
}

/// The states of the entries once `is` holds for them.
async fn states(bench: &Bench, is: impl Fn(&[ScriptEntryStateOwned]) -> bool) -> Vec<ScriptEntryStateOwned> {
    let from = Instant::now();
    loop {
        let states: Vec<_> = entries(bench).into_iter().map(|entry| entry.state).collect();
        if is(&states) {
            return states;
        }
        assert!(from.elapsed() < WAIT_MAX, "the entries come to it: {states:?}");
        turn(from).await;
    }
}

fn is_armed(state: &ScriptEntryStateOwned) -> bool {
    matches!(state, ScriptEntryStateOwned::Armed { .. })
}

/// Waits until the script of the one entry runs, and made itself known to the test as number `nth`.
async fn runs(bench: &Bench, language: &Told, nth: usize) {
    states(bench, |states| states.iter().all(is_armed)).await;
    let from = Instant::now();
    while language.count() <= nth {
        turn(from).await;
    }
}

async fn stop(bench: &Bench) {
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
}

/// Lets the bench go on for `millis` of the test's clock.
async fn passes(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

#[tokio::test(start_paused = true)]
async fn a_script_starts_and_ends_with_each_recording() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    passes(500).await;
    assert_eq!(entries(&bench)[0].state, ScriptEntryStateOwned::Idle, "nothing records yet");
    for nth in 0..2 {
        record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
        runs(&bench, &language, nth).await;
        // another source joins the same recording
        record(&bench, of_pw0(&["console[1].received"])).await.expect("it joins");
        passes(500).await;
        assert_eq!(language.count(), nth + 1, "one script for one recording");
        stop(&bench).await;
        states(&bench, |states| matches!(states, [ScriptEntryStateOwned::Stopped(_)])).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_recording_that_starts_no_entry_tells_nothing_of_scripts() {
    let bench = Bench::new();
    let mut follower = Follower::new(&bench).await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    passes(500).await;
    stop(&bench).await;
    passes(500).await;
    let seen = follower.seen();
    assert!(seen.contains(&ChangeKind::Capture), "it recorded: {seen:?}");
    assert!(!seen.contains(&ChangeKind::Scripts), "{seen:?}");
}

#[tokio::test(start_paused = true)]
async fn a_script_marks_what_it_waited_for_and_stops_the_recording() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    runs(&bench, &language, 0).await;
    bench.device.consoles()[0].receive("brown-out");
    recorded(&bench, tape, 1).await;

    let track = language.console().await;
    let item = language.item(&track, &json!("0 s")).await;
    assert!(item["line"].as_str().is_some_and(|line| line.contains("brown-out")), "{item}");
    assert!(language.fires(0).await, "the first time in this minute");
    let mark = json!({ "target": { "Time": item["at"] }, "name": "brown-out", "kind": "Issue" });
    language.calls(0, "view.mark", mark).await.expect("marked");
    let is_once = |state: &ScriptEntryStateOwned| matches!(state, ScriptEntryStateOwned::Armed { fired, .. } if fired.get() == 1);
    states(&bench, |states| states.iter().all(is_once)).await;
    // the stop of the recording stops the script that asked for it, maybe before it has the answer
    language.calls(0, "capture.stop", json!({ "sources": null })).await.ok();
    states(&bench, |states| matches!(states, [ScriptEntryStateOwned::Stopped(_)])).await;

    let state = bench.served.capture().state(&Bench::person()).await.expect("readable");
    assert!(matches!(state, CaptureState::Idle), "{state:?}");
    let page = bench.served.session().threads().user_items(&Bench::person(), None, 50).await.expect("readable");
    let is_mark = |what: &UserItemKindOwned| matches!(what, UserItemKindOwned::Marker { name, .. } if name.as_str() == "brown-out");
    assert_eq!(page.items.iter().filter(|item| is_mark(&item.what)).count(), 1, "one marker");
}

#[tokio::test(start_paused = true)]
async fn the_eleventh_firing_in_a_minute_is_left_out() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    runs(&bench, &language, 0).await;
    let mut fired = Vec::new();
    for _ in 0..11 {
        fired.push(language.fires(0).await);
    }
    assert_eq!(fired.iter().filter(|may| **may).count(), 10, "{fired:?}");
    assert!(!fired[10], "the last one is the one left out");
    let counts = |state: &ScriptEntryStateOwned| match state {
        ScriptEntryStateOwned::Armed { fired, left_out, .. } => (fired.get(), left_out.get()),
        other => panic!("armed: {other:?}"),
    };
    assert_eq!(counts(&entries(&bench)[0].state), (10, 1));
    passes(61_000).await;
    assert!(language.fires(0).await, "the next minute counts anew");
    assert_eq!(counts(&entries(&bench)[0].state), (11, 1));
}

#[tokio::test(start_paused = true)]
async fn an_entry_says_how_often_its_script_acts() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, r#"{"per_minute": 1}"#).await;
    agree(&bench).await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    runs(&bench, &language, 0).await;
    assert_eq!([language.fires(0).await, language.fires(0).await], [true, false]);
    let by_person = bench.served.scripts().entries().fire(&Bench::person()).await;
    assert!(by_person.is_err(), "for a script that a recording started alone: {by_person:?}");
}

#[tokio::test(start_paused = true)]
async fn a_setting_out_of_range_starts_nothing_and_says_why() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, r#"{"per_minute": 601}"#).await;
    agree(&bench).await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let states = states(&bench, |states| matches!(states, [ScriptEntryStateOwned::Refused { .. }])).await;
    assert!(format!("{states:?}").contains("per_minute"), "{states:?}");
    assert_eq!(language.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_slow_script_loses_no_item_and_holds_none_up() {
    const ITEMS: usize = 20;
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    runs(&bench, &language, 0).await;
    let mut track = Json::Null;
    let mut seen = Vec::new();
    let mut after = json!("0 s");
    for nth in 0..ITEMS {
        passes(1_000).await;
        bench.device.consoles()[0].receive(&format!("item {nth:02}"));
        // the script does nothing meanwhile: the recording does not wait for it
        recorded(&bench, tape, nth + 1).await;
        if nth == 0 {
            track = language.console().await;
            let first = language.item(&track, &after).await;
            seen.push(first["line"].to_string());
            after = next_after(&first);
        }
    }
    let lies = |state: &ScriptEntryStateOwned| matches!(state, ScriptEntryStateOwned::Armed { behind, .. } if behind.get() >= 19_000);
    states(&bench, |states| states.iter().all(lies)).await;
    for _ in 1..ITEMS {
        let item = language.item(&track, &after).await;
        seen.push(item["line"].to_string());
        after = next_after(&item);
    }
    for (nth, line) in seen.iter().enumerate() {
        assert!(line.contains(&format!("item {nth:02}")), "each once and in order: {seen:?}");
    }
    let is_there = |state: &ScriptEntryStateOwned| matches!(state, ScriptEntryStateOwned::Armed { behind, .. } if behind.get() == 0);
    states(&bench, |states| states.iter().all(is_there)).await;
}

/// The time 1 ns after `item` starts, as a script gives it. A float would not do: a short text is read as an `f32`, whose
/// steps are longer than 1 us from 16 s on.
fn next_after(item: &Json) -> Json {
    let at = item["at"].as_str().expect("a time as text");
    let quantity = ww_quantity::parse_quantity(at, None).expect("a time");
    let nanos = Decimal::of(&quantity).and_then(|time| time.at(NANO)).expect("whole nanoseconds");
    let nanos = i64::try_from(nanos).expect("a time of the session");
    Value::Time(SessionTime::new(Nanos::new(nanos + 1))).to_json()
}

#[tokio::test(start_paused = true)]
async fn an_agents_recording_starts_the_scripts_with_the_agents_rights() {
    let bench = Bench::new();
    let language = told(&bench);
    // the person agreed to nothing
    put(&bench, "").await;
    bench.served.capture().record(&Bench::agent(), of_pw0(&[CONSOLE])).await.expect("a tape");
    runs(&bench, &language, 0).await;
    let ran = bench.served.scripts().runs(&Bench::agent()).await.expect("readable");
    let by: Vec<_> = ran.iter().map(|run| run.started_by).collect();
    assert_eq!(by, [Bench::agent_id()]);
}

#[tokio::test(start_paused = true)]
async fn what_nobody_agreed_to_does_not_start() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    states(&bench, |states| matches!(states, [ScriptEntryStateOwned::Skipped(_)])).await;
    assert_eq!(language.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_recording_by_a_script_arms_nothing() {
    let bench = Bench::new();
    let language = told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    let by_hand = agent(&bench).program("act capture.record").await;
    let started = agent(&bench).run(by_hand, false).await;
    started.expect("an agent's script starts");
    let from = Instant::now();
    while language.count() == 0 {
        turn(from).await;
    }
    let spec = json!({ "spec": { "sources": [{ "role": "pw0", "path": CONSOLE }], "onto": "Gathering" } });
    language.calls(0, "capture.record", spec).await.expect("it records");
    passes(1_000).await;
    assert_eq!(entries(&bench)[0].state, ScriptEntryStateOwned::Idle);
    assert_eq!(language.count(), 1, "only the one started by hand");
}

#[tokio::test(start_paused = true)]
async fn a_project_from_elsewhere_starts_nothing() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("sent.wwt");
    let cx = Bench::person();
    let bench = Bench::on_files();
    told(&bench);
    put(&bench, "").await;
    agree(&bench).await;
    bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    drop(bench);

    let bench = Bench::on_files_at([8; 16], crate::WALL_ZERO);
    let language = told(&bench);
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    passes(1_000).await;
    assert_eq!(entries(&bench)[0].state, ScriptEntryStateOwned::Idle, "it stays silent");
    assert_eq!(language.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_entry_without_a_place_starts_as_one_comes_free() {
    let bench = Bench::new();
    let language = told(&bench);
    for _ in 0..=SCRIPT_RUNS_MAX {
        put(&bench, "").await;
    }
    agree(&bench).await;
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let count = |states: &[ScriptEntryStateOwned]| states.iter().filter(|state| is_armed(state)).count();
    let states_then = states(&bench, |states| count(states) == SCRIPT_RUNS_MAX).await;
    assert_eq!(states_then.iter().filter(|state| **state == ScriptEntryStateOwned::Waiting).count(), 1);
    // a script makes itself known on a thread of its own, after its entry says that it runs
    let from = Instant::now();
    while language.count() < SCRIPT_RUNS_MAX {
        turn(from).await;
    }
    assert_eq!(language.count(), SCRIPT_RUNS_MAX);
    let first: ScriptRunId = {
        let ran = bench.served.scripts().runs(&Bench::person()).await.expect("readable");
        ran.last().expect("they run").run
    };
    bench.served.scripts().stop(&Bench::person(), first).await.expect("it runs");
    let ended = |states: &[ScriptEntryStateOwned]| states.iter().any(|state| matches!(state, ScriptEntryStateOwned::Stopped(_)));
    states(&bench, |states| ended(states) && count(states) == SCRIPT_RUNS_MAX).await;
}

/// Another agent comes on the connection of the one that records, before the last entry got a place.
#[tokio::test(start_paused = true)]
async fn an_entry_without_a_place_starts_for_nobody_who_gets_the_connection() {
    let bench = Bench::new();
    let _language = told(&bench);
    for _ in 0..=SCRIPT_RUNS_MAX {
        put(&bench, "").await;
    }
    agree(&bench).await;
    bench.served.capture().record(&Bench::agent(), of_pw0(&[CONSOLE])).await.expect("a tape");
    let count = |states: &[ScriptEntryStateOwned]| states.iter().filter(|state| is_armed(state)).count();
    states(&bench, |states| count(states) == SCRIPT_RUNS_MAX).await;
    replaces_the_agent(&bench);
    let ran = bench.served.scripts().runs(&Bench::person()).await.expect("readable");
    let first = ran.last().expect("they run").run;
    bench.served.scripts().stop(&Bench::person(), first).await.expect("it runs");
    let why = |state: &ScriptEntryStateOwned| match state {
        ScriptEntryStateOwned::Refused { why } => Some(why.to_string()),
        _ => None,
    };
    let states = states(&bench, |states| states.iter().any(|state| why(state).is_some())).await;
    assert!(states.iter().filter_map(why).all(|why| why.contains("is gone")), "{states:?}");
    let runs = bench.served.scripts().runs(&Bench::person()).await.expect("readable");
    assert_eq!(runs.len(), SCRIPT_RUNS_MAX, "no script more began");
}

async fn notify(bench: &Bench, cx: &CallContext, says: &str) -> Result<(), CallError<SessionError>> {
    bench.served.session().notify(cx, text(says)).await
}

/// The limit `reply` was refused for.
#[track_caller]
fn limit(reply: Result<(), CallError<SessionError>>) -> u32 {
    match reply {
        Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })) => max,
        other => panic!("a limit: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_notice_names_who_says_it_once_a_second() {
    let bench = Bench::new();
    let (person, agent) = (Bench::person(), Bench::agent());
    notify(&bench, &agent, "3V3\ndipped").await.expect("shown");
    assert_eq!(limit(notify(&bench, &agent, "again").await), 1, "the second within a second");
    notify(&bench, &person, "mine").await.expect("each caller counts for itself");
    assert!(notify(&bench, &agent, " \n ").await.is_err(), "it says nothing");
    let said: Vec<_> = bench.commands.take_notices().into_iter().map(|notice| (notice.by, notice.text)).collect();
    let expected = [
        (Bench::agent_id(), "3V3 dipped".to_owned()),
        (Bench::person_id(), "mine".to_owned()),
    ];
    assert_eq!(said, expected);
    assert!(bench.commands.take_notices().is_empty(), "each is shown once");
    passes(1_000).await;
    notify(&bench, &agent, "again").await.expect("a second later");
}

#[tokio::test(start_paused = true)]
async fn at_most_32_notices_wait_for_a_window() {
    let bench = Bench::new();
    let cx = Bench::person();
    for nth in 0..32 {
        notify(&bench, &cx, &format!("notice {nth}")).await.expect("it waits");
        passes(1_000).await;
    }
    assert_eq!(limit(notify(&bench, &cx, "one more").await), 32, "it is told, not dropped");
    assert_eq!(bench.commands.take_notices().len(), 32);
    notify(&bench, &cx, "one more").await.expect("there is room again");
}

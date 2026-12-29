//! A program through the app's own command API and its gate, at Portwright's mock.

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Connection, Joining, Settings, actor_id};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, ActorKind, AnswerOwned, Face, SessionTime, TimeRange};
use sw_commands::{Commands, Limits, Served, Tick};
use sw_decode_api::DecoderKind;
use sw_mock_portwright::MockPortwright;
use sw_paths::Folders;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits as ScriptLimits, MadeTrack, Samples, Table, Value};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned,
    ScriptUse, Scripts as _, ScriptsError,
};
use sw_script_rhai::Rhai;
use sw_session_host::{Clock, SystemClock, Threads};
use sw_settings::{ScriptEnd, ScriptsSettings};
use wire_weaver::call::{BoxFuture, CallError};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index, Nanos};
use ww_uart::RxChunkOwned;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// The connection of the agent.
const AGENT: Connection = Connection(1);

/// Switches plug VBUS on, prints it, and off at its end.
const SWITCH: &str = r##"
on_end(|| { pw0.plug.vbus_mode = "ForceOff"; });
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
print(pw0.plug.vbus);
print(pw0.plug.vbus_mode.len());
"##;

/// How many times as fast as the PC's own the clock of [Fast] runs.
const FAST: i64 = 100;

/// The PC's clock, sped up.
struct Fast(SystemClock);

impl Clock for Fast {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.now().raw().saturating_mul(FAST)))
    }

    fn wall_zero(&self) -> Tick {
        self.0.wall_zero()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(SessionTime::new(Nanos::new(at.raw() / FAST)))
    }
}

pub(crate) struct Bench {
    pub(crate) commands: Commands,
    pub(crate) served: Served,
    pub(crate) mock: MockPortwright,
}

impl Bench {
    pub(crate) fn new() -> Self {
        Self::with(ScriptsSettings::default())
    }

    pub(crate) fn with(settings: ScriptsSettings) -> Self {
        Self::over(settings, |actors, clock| Commands::new(actors, clock, Arc::new(Threads), [7; 16]))
    }

    /// One that keeps its files under `root`, as the app does.
    pub(crate) fn on_files(root: PathBuf) -> Self {
        let folders = Folders::under(root);
        Self::over(ScriptsSettings::default(), |actors, clock| {
            Commands::on_files(actors, clock, Arc::new(Threads), folders, [7; 16], Limits::default()).expect("its files are made")
        })
    }

    /// One whose time runs [FAST] times as fast: a limit of seconds is reached at once.
    pub(crate) fn on_a_fast_clock() -> Self {
        Self::timed(Arc::new(Fast(SystemClock::new())), ScriptsSettings::default(), |actors, clock| {
            Commands::new(actors, clock, Arc::new(Threads), [7; 16])
        })
    }

    fn over(settings: ScriptsSettings, make: impl FnOnce(Arc<Actors>, Arc<SystemClock>) -> Commands) -> Self {
        Self::timed(Arc::new(SystemClock::new()), settings, make)
    }

    fn timed<C: Clock>(clock: Arc<C>, settings: ScriptsSettings, make: impl FnOnce(Arc<Actors>, Arc<C>) -> Commands) -> Self {
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let agent = Joining {
            name: "claude-code",
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: None,
        };
        actors.join(AGENT, &agent, clock.now()).expect("the agent joins");
        let commands = make(Arc::new(actors), clock);
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        commands.use_scripts(Arc::new(Rhai), settings);
        let mock = MockPortwright::start();
        commands.mount("pw0", mock.api()).expect("pw0 is a role");
        Self { served: commands.clone().served(), commands, mock }
    }

    /// Runs `text` as the caller of `cx`, who saw its list when `seen`.
    pub(crate) fn start(&self, cx: &CallContext, text: &str, seen: bool) -> Result<ScriptRunId, CallError<ScriptsError>> {
        let known = block_on(self.served.scripts().list(cx))?.len();
        self.start_as(cx, (&format!("switch {known}"), text), seen)
    }

    /// [Self::start] of a script of this name and text.
    pub(crate) fn start_as(
        &self,
        cx: &CallContext,
        (name, text): (&str, &str),
        seen: bool,
    ) -> Result<ScriptRunId, CallError<ScriptsError>> {
        block_on(async {
            let new = NewScriptOwned {
                name: MaxLen::new(name.to_owned()).expect("a name"),
                used_as: ScriptUse::Program,
                text: MaxLen::new(text.to_owned()).expect("a text"),
            };
            let script = self.served.scripts().create(cx, new).await?;
            let CheckReportOwned { revision, list, .. } = self.served.scripts().check(cx, script).await?;
            let seen = seen.then_some(list);
            self.served
                .scripts()
                .run(cx, ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen })
                .await
        })
    }

    /// How `run` ended.
    pub(crate) fn ended(&self, run: ScriptRunId) -> ScriptRunOwned {
        self.until(|| {
            let status = block_on(self.served.scripts().status(&person(), run)).expect("the run is kept");
            status.ended.is_some().then_some(status)
        })
    }

    /// What `look` gives, once it does.
    #[track_caller]
    pub(crate) fn until<T>(&self, look: impl Fn() -> Option<T>) -> T {
        let from = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(from.elapsed() < WAIT_MAX, "it comes in time");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits until `run` is as `is_so` says.
    #[track_caller]
    pub(crate) fn is(&self, run: ScriptRunId, is_so: impl Fn(&ScriptRunStateOwned) -> bool) {
        self.until(|| {
            let status = block_on(self.served.scripts().status(&person(), run)).expect("the run is kept");
            is_so(&status.state).then_some(())
        });
    }

    pub(crate) fn stop(&self, run: ScriptRunId) {
        block_on(self.served.scripts().stop(&person(), run)).expect("the run is known");
    }

    /// The mode of plug VBUS.
    pub(crate) fn vbus_mode(&self) -> String {
        self.mock.look(|state| format!("{:?}", state.plug_vbus_mode))
    }

    pub(crate) fn lines(&self, run: ScriptRunId) -> Vec<String> {
        let page = block_on(self.served.scripts().output(&person(), run, Index::new(0), 100)).expect("the run is kept");
        page.lines.iter().map(|line| line.text.to_string()).collect()
    }

    /// Who made each act and its command, oldest first.
    pub(crate) fn acts(&self) -> Vec<(ActorId, String)> {
        let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
        let acts = block_on(self.served.actors().acts(&person(), all, None, 200)).expect("readable");
        acts.iter().map(|act| (act.actor, act.path.to_string())).collect()
    }
}

pub(crate) fn person() -> CallContext {
    CallContext::local()
}

pub(crate) fn agent() -> CallContext {
    CallContext::local().with_connection(ConnectionId(AGENT.0))
}

#[test]
fn a_persons_script_switches_the_dongle_once_its_list_was_seen() {
    let bench = Bench::new();
    let unseen = bench.start(&person(), SWITCH, false).expect_err("its list is new");
    assert!(matches!(unseen, CallError::Api(ScriptsError::Unseen)), "{unseen:?}");

    let bench = Bench::new();
    let run = bench.start(&person(), SWITCH, true).expect("it starts");
    let ended = bench.ended(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    assert_eq!(bench.lines(run), ["On", "1"], "a method on a property");
    let mode = bench.mock.look(|state| format!("{:?}", state.plug_vbus_mode));
    assert_eq!(mode, "ForceOff", "its on_end switched it off");
    assert_ne!(ended.actor, ended.started_by, "it acts under a name of its own");
    let acts = bench.acts();
    let of_script = acts.iter().filter(|(actor, path)| *actor == ended.actor && path == "devices.pw0.plug.vbus_mode");
    assert_eq!(of_script.count(), 2, "two writes, none of them from the method: {acts:?}");
}

#[test]
fn an_agents_script_asks_as_the_agent_does_and_a_no_ends_it() {
    let bench = refused(LEAVE_ON, VBUS_MODE);
    assert_eq!(bench.vbus_mode(), "ForceOff");
}

/// The time after which the plug goes off asks as its switch does.
#[test]
fn an_agent_asks_before_it_sets_when_the_plug_goes_off() {
    let bench = refused(r#"pw0.plug.vbus_off_after = q("300 s");"#, "devices.pw0.plug.vbus_off_after");
    assert!(bench.mock.look(|state| state.off_after.end_us().is_none()), "nothing was set");
}

/// A session in which an agent's script `text` asked to write `path`, the person said no, and the run failed.
fn refused(text: &str, path: &str) -> Bench {
    let bench = Bench::new();
    let run = bench.start(&agent(), text, true).expect("it starts");
    let filter = ApprovalFilter { actor: None, pending: true };
    let asked = bench.until(|| {
        let status = block_on(bench.served.scripts().status(&person(), run)).expect("the run is kept");
        assert!(status.ended.is_none(), "it asks first: {status:?}");
        let pending = block_on(bench.served.actors().approvals(&person(), filter.clone())).expect("readable");
        pending.iter().next().cloned()
    });
    assert_eq!(asked.path.as_str(), path);
    // the actor waits before the run is told of it: a condition, not a moment
    bench.is(run, |state| matches!(state, ScriptRunStateOwned::Asking { path: asked } if asked.as_str() == path));
    assert_ne!(asked.actor, actor_id("roman"));
    block_on(bench.served.actors().answer(
        &person(),
        asked.id,
        AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("a reason") },
    ))
    .expect("the person answers");
    let ended = bench.ended(run);
    assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "{ended:?}");
    bench
}

/// Switches plug VBUS on and leaves it so.
pub(crate) const LEAVE_ON: &str = r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };"##;
/// The property it writes.
pub(crate) const VBUS_MODE: &str = "devices.pw0.plug.vbus_mode";

#[test]
fn a_property_left_away_from_its_value_is_listed() {
    let bench = Bench::new();
    let ended = bench.ended(bench.start(&person(), LEAVE_ON, true).expect("it starts"));
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    let left_on: Vec<_> = ended.left_on.iter().map(|left| left.path.as_str()).collect();
    assert_eq!(left_on, [VBUS_MODE]);
    assert_ne!(bench.vbus_mode(), "ForceOff", "it is still on");
}

#[test]
fn a_run_puts_its_properties_back_through_the_gate() {
    let settings = ScriptsSettings { at_end: ScriptEnd::PutBack, ..ScriptsSettings::default() };
    let bench = Bench::with(settings);
    let ended = bench.ended(bench.start(&person(), LEAVE_ON, true).expect("it starts"));
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    assert_eq!(bench.vbus_mode(), "ForceOff", "it is as before the run");
    assert!(ended.left_on.is_empty(), "nothing is left on: {:?}", ended.left_on);
    let acts = bench.acts();
    let writes = acts.iter().filter(|(actor, path)| *actor == ended.actor && path == VBUS_MODE);
    assert_eq!(writes.count(), 2, "the way back is an act of the script too: {acts:?}");
}

/// Switches plug VBUS on and waits; at its end it writes `last`, then `ForceOff`.
pub(crate) fn on_and_wait(last: &str) -> String {
    let on = r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };"##;
    let end = format!(r##"on_end(|| {{ try {{ {last} }} catch {{ print("refused"); }} pw0.plug.vbus_mode = "ForceOff"; }});"##);
    format!("{end}\n{on}\nprint(\"on\"); sleep(q(\"1 h\"));")
}

impl Bench {
    /// Starts `text` as the agent, says yes to what it asks once, and waits for its first line.
    pub(crate) fn agent_runs(&self, text: &str) -> ScriptRunId {
        let run = self.start(&agent(), text, true).expect("it starts");
        let filter = ApprovalFilter { actor: None, pending: true };
        let asked = self.until(|| {
            let pending = block_on(self.served.actors().approvals(&person(), filter.clone())).expect("readable");
            pending.iter().next().cloned()
        });
        block_on(self.served.actors().answer(&person(), asked.id, AnswerOwned::Once)).expect("the person answers");
        self.until(|| (!self.lines(run).is_empty()).then_some(()));
        run
    }
}

#[test]
fn stopping_an_agent_ends_its_script_which_switches_off_what_it_switched_on() {
    let bench = Bench::new();
    let run = bench.agent_runs(&on_and_wait(r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("9 V") } };"##));
    assert_ne!(bench.vbus_mode(), "ForceOff", "it is on");
    block_on(bench.served.actors().stop(&person(), None)).expect("the person stops the agent");
    let ended = bench.ended(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Stopped, "the stop ended it");
    assert_eq!(bench.lines(run), ["on", "refused"], "another value is no way back");
    assert_eq!(bench.vbus_mode(), "ForceOff", "its on_end switched it off, without a question");
    assert!(ended.left_on.is_empty(), "nothing is left on: {:?}", ended.left_on);
}

#[test]
fn a_run_whose_agent_was_stopped_is_put_back() {
    let bench = Bench::with(ScriptsSettings { at_end: ScriptEnd::PutBack, ..ScriptsSettings::default() });
    let run = bench.agent_runs(&format!("{LEAVE_ON}\nprint(\"on\"); sleep(q(\"1 h\"));"));
    block_on(bench.served.actors().stop(&person(), None)).expect("the person stops the agent");
    bench.ended(run);
    assert_eq!(bench.vbus_mode(), "ForceOff", "it is as before the run");
}

/// Makes a track, puts an item on it 1 s from now, and has it as `capture.tracks` lists it.
const MADE_TRACK: &str = r#"
let made = capture.create_tracks(#{ tape: (), tracks: [#{ name: "rail", kind: "Points", unit: "V" }] })[0];
capture.append(made, [#{ at: now() + q("1 s"), end: (), value: #{ Quantity: q("3.3 V") } }]);
let listed = capture.tracks(#{ tape: (), source: (), name: "rail" }, (), 1).tracks[0];
"#;

#[test]
fn a_track_of_the_store_gives_its_next_item() {
    for track in ["made", "listed", "listed.track"] {
        let bench = Bench::new();
        let text = format!("{MADE_TRACK} print({track}.next(q(\"5 s\")).text);");
        let run = bench.start(&person(), &text, true).expect("it starts");
        let ended = bench.ended(run);
        assert_eq!(ended.state, ScriptRunStateOwned::Done, "{track}");
        assert!(bench.lines(run)[0].contains("3.3"), "{track}: {:?}", bench.lines(run));
    }
}

#[test]
fn an_ended_stream_is_told_apart_from_a_late_item() {
    let bench = Bench::new();
    let first = bench.start(&person(), r#"print("one");"#, true).expect("it starts");
    bench.ended(first);
    let text = format!(
        r#"let rx = scripts.follow({}); let item = ();
        loop {{ item = rx.next(q("5 s")); if item == "Ended" || item == () {{ break; }} }}
        print(item); print(rx.next()); print(pw0.pd_log.open().next(q("1 ms")) == ());"#,
        first.0
    );
    let run = bench.start(&person(), &text, true).expect("it starts");
    let ended = bench.ended(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    assert_eq!(bench.lines(run), ["Ended", "Ended", "true"]);
}

#[test]
fn a_loss_in_a_stream_is_told_before_the_item_after_it() {
    let bench = Bench::new();
    let chunk = |text: &str| RxChunkOwned {
        end: None,
        flags: None,
        bytes: MaxLen::new(text.as_bytes().to_vec()).expect("a chunk"),
    };
    bench.mock.feed("uart[0].rx", None, &chunk("ab"));
    bench.mock.lose("uart[0].rx", Count::new(2));
    bench.mock.feed("uart[0].rx", None, &chunk("ef"));
    let text = r#"
        let rx = pw0.uart[0].rx.open();
        for turn in 0..2 { print(text(from_hex(rx.next(q("5 s")).bytes))); }"#;
    let run = bench.start(&person(), text, true).expect("it starts");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Done);
    assert_eq!(bench.lines(run), ["ab", "2 bytes or items of a stream are missing here", "ef"]);
}

#[test]
fn a_long_output_says_which_file_holds_all_of_it() {
    let root = std::env::temp_dir().join(format!("sw_script_rhai-output-{}", std::process::id()));
    let bench = Bench::on_files(root.clone());
    let run = bench.start(&person(), "for line in 0..10_500 { print(line); }", true).expect("it starts");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Done);
    let last = block_on(bench.served.scripts().output(&person(), run, Index::new(10_500), 1)).expect("the run is kept");
    let last = last.lines.first().expect("the run ends with the place of its output").text.to_string();
    let path = last.strip_prefix("the whole output is in ").unwrap_or_else(|| panic!("no place: {last}"));
    let written = std::fs::read_to_string(path).expect("the file is there");
    let lines: Vec<_> = written.lines().filter_map(|line| line.split('\t').nth(1)).collect();
    assert_eq!((lines.len(), lines[0], lines[10_499]), (10_500, "0", "10499"));
    drop(bench);
    std::fs::remove_dir_all(root).expect("the test's own folder goes");
}

#[test]
fn a_stop_ends_a_long_sleep_at_once() {
    let bench = Bench::new();
    let run = bench.start(&person(), r#"on_end(|| print("off")); sleep(q("1 h"));"#, true).expect("it starts");
    bench.is(run, |state| *state == ScriptRunStateOwned::Waiting);
    let from = Instant::now();
    bench.stop(run);
    let ended = bench.ended(run);
    assert!(from.elapsed() < Duration::from_millis(100), "it took {:?}", from.elapsed());
    assert_eq!(ended.state, ScriptRunStateOwned::Stopped);
    assert_eq!(bench.lines(run), ["off"], "its cleanup ran");
}

#[test]
fn a_held_run_goes_on_and_a_stop_ends_one() {
    let bench = Bench::new();
    let run = bench.start(&person(), r#"loop { sleep(q("1 ms")); }"#, true).expect("it starts");
    let pause = |paused| block_on(bench.served.scripts().pause(&person(), run, paused)).expect("the run is known");
    pause(true);
    bench.is(run, |state| *state == ScriptRunStateOwned::Paused);
    pause(false);
    bench.is(run, |state| *state != ScriptRunStateOwned::Paused);
    pause(true);
    bench.is(run, |state| *state == ScriptRunStateOwned::Paused);
    bench.stop(run);
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
}

#[test]
fn a_device_that_connects_during_a_run_is_found() {
    let bench = Bench::new();
    let text = r#"print("waits"); loop { try { print(pw1.plug.vbus); break; } catch { sleep(q("10 ms")); } }"#;
    let run = bench.start(&person(), text, true).expect("it starts");
    bench.until(|| (!bench.lines(run).is_empty()).then_some(()));
    let mock = MockPortwright::start();
    bench.commands.mount("pw1", mock.api()).expect("pw1 is a role");
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Done);
    assert_eq!(bench.lines(run).len(), 2, "it read the new device");
}

#[test]
fn who_follows_an_ended_run_hears_of_it_before_its_lines() {
    let bench = Bench::new();
    let run = bench.start(&person(), r#"print("one"); print("two");"#, true).expect("it starts");
    bench.ended(run);
    let events = block_on(async {
        let opened = bench.served.scripts().follow(&person(), run).await.expect("the stream opens");
        let ((), events) = opened.expect("the run is known");
        events.map(|event| event.expect("an event")).collect::<Vec<_>>().await
    });
    let told: Vec<_> = events
        .iter()
        .map(|event| match event {
            ScriptRunEventOwned::Info(run) => format!("{} lines", run.lines.get()),
            ScriptRunEventOwned::Printed(line) => line.text.to_string(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(told, ["2 lines", "one", "two"]);
}

/// Checks that the agent's `call` waits for the person and is refused at a no.
#[track_caller]
fn asks_first(bench: &Bench, call: impl Future<Output = bool>) {
    let mut call = std::pin::pin!(call);
    let answered = block_on(futures_lite::future::poll_once(&mut call));
    assert_eq!(answered, None, "it waits for the person");
    let filter = ApprovalFilter { actor: None, pending: true };
    let pending = block_on(bench.served.actors().approvals(&person(), filter)).expect("readable");
    let asked = pending.iter().next().expect("a question of the agent");
    let refuse = AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("a reason") };
    block_on(bench.served.actors().answer(&person(), asked.id, refuse)).expect("the person answers");
    assert!(!block_on(call), "it is refused");
}

#[test]
fn an_agent_that_stops_an_actor_asks_first_when_a_person_started_its_run() {
    for is_named in [true, false] {
        // a question the person refused is not put again at once, so each has a bench of its own
        let bench = Bench::new();
        let run = bench.start(&person(), &on_and_wait(""), true).expect("it starts");
        bench.until(|| (!bench.lines(run).is_empty()).then_some(()));
        let status = || block_on(bench.served.scripts().status(&person(), run)).expect("the run is kept");
        let actor = status().actor;
        let whom = is_named.then_some(actor);
        asks_first(&bench, async { bench.served.actors().stop(&agent(), whom).await.is_ok() });
        assert!(status().ended.is_none(), "it still runs");
        block_on(bench.served.actors().stop(&person(), Some(actor))).expect("a person stops it unasked");
        bench.ended(run);
        block_on(bench.served.actors().stop(&agent(), None)).expect("no run of a person is left: a stop is free");
    }
}

#[test]
fn what_an_unanswered_on_end_leaves_on_is_listed() {
    let bench = Bench::new();
    let run = bench.start(&person(), &on_and_wait(""), true).expect("it starts");
    bench.until(|| (!bench.lines(run).is_empty()).then_some(()));
    bench.mock.stuck(true);
    bench.stop(run);
    let left = bench.left_on(run);
    assert_eq!(left, [VBUS_MODE], "the dongle never said that it is off");
}

#[test]
fn an_agent_that_leaves_ends_its_script_which_switches_off_what_it_switched_on() {
    let bench = Bench::new();
    let run = bench.agent_runs(&on_and_wait(""));
    assert_ne!(bench.vbus_mode(), "ForceOff", "it is on");
    bench.commands.actors().leave(AGENT);
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
    assert_eq!(bench.vbus_mode(), "ForceOff", "without a question");
}

#[test]
fn a_write_the_dongle_never_answered_is_taken_back_when_the_agent_is_stopped() {
    let bench = Bench::new();
    // its end may come before the dongle answers again, so it asks until it does
    let off = r#"loop { try { pw0.plug.vbus_mode = "ForceOff"; break; } catch { } } print("off");"#;
    let text = format!("on_end(|| {{ {off} }}); {LEAVE_ON}");
    let run = bench.start(&agent(), &text, true).expect("it starts");
    let filter = ApprovalFilter { actor: None, pending: true };
    let asked = bench.until(|| {
        let pending = block_on(bench.served.actors().approvals(&person(), filter.clone())).expect("readable");
        pending.iter().next().cloned()
    });
    let missed = bench.mock.miss_a_write();
    block_on(bench.served.actors().answer(&person(), asked.id, AnswerOwned::Once)).expect("the person answers");
    // the write reached the dongle before the stop, and the dongle answers again before `on_end` writes
    bench.until(|| missed.has_come().then_some(()));
    block_on(bench.served.actors().stop(&person(), None)).expect("the person stops the agent");
    bench.ended(run);
    assert_eq!(bench.lines(run), ["off"], "the write may have been done, so its way back is open");
}

#[test]
fn a_call_that_nobody_allowed_leaves_nothing_to_take_back() {
    let bench = Bench::new();
    let text = format!(r#"on_end(|| {{ pw0.plug.vbus_mode = "ForceOff"; print("off"); }}); {LEAVE_ON}"#);
    let run = bench.start(&agent(), &text, true).expect("it starts");
    bench.is(run, |state| matches!(state, ScriptRunStateOwned::Asking { .. }));
    block_on(bench.served.actors().stop(&person(), None)).expect("the person stops the agent");
    let ended = bench.ended(run);
    let lines = bench.lines(run);
    assert!(!lines.iter().any(|line| line == "off"), "a stopped agent switches nothing: {lines:?}");
    assert!(ended.left_on.is_empty(), "nothing was switched on: {:?}", ended.left_on);
}

/// Rhai in a process that ends once the script is through, before any `on_end`.
pub(crate) struct Dies;

impl Language for Dies {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        Rhai.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &ScriptLimits) -> Result<(), Fault> {
        Rhai.run(text, host, limits)?;
        // as the app does when the output of the process closes
        host.lost();
        let message = "the process ended".to_owned();
        Err(Fault { kind: FaultKind::Died, at: None, message })
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &ScriptLimits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        Rhai.analyse(text, input, settings, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &ScriptLimits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        Rhai.decoder(name, text, limits, go)
    }
}

#[test]
fn a_run_whose_process_ended_is_put_back_whatever_the_settings_say() {
    for at_end in [ScriptEnd::ListLeftOn, ScriptEnd::Nothing] {
        let settings = ScriptsSettings { at_end, ..ScriptsSettings::default() };
        let bench = Bench::with(settings);
        bench.commands.use_scripts(Arc::new(Dies), settings);
        let ended = bench.ended(bench.start(&person(), LEAVE_ON, true).expect("it starts"));
        assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "{:?}", ended.state);
        assert_eq!(bench.vbus_mode(), "ForceOff", "it is as before the run");
        assert!(ended.left_on.is_empty(), "nothing is left on: {:?}", ended.left_on);
    }
}

#[test]
fn a_variable_keeps_its_value_when_a_device_of_its_name_connects() {
    let bench = Bench::new();
    let text = r#"let volts = 5; print("waits"); loop { try { print(pw1.plug.vbus); break; } catch { sleep(q("10 ms")); } } print(volts);"#;
    let run = bench.goes_on(text);
    let (one, other) = (MockPortwright::start(), MockPortwright::start());
    bench.commands.mount("volts", other.api()).expect("volts is a role");
    bench.commands.mount("pw1", one.api()).expect("pw1 is a role");
    bench.ended(run);
    assert_eq!(bench.lines(run).last().map(String::as_str), Some("5"), "the script's own variable");
}

//! A script tried on the demo, in an app with a pretend dongle.

use crate::commands::Commands;
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use sw_actors::{Actors, Connection, Joining, Settings};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face, SessionSpan};
use sw_decode_api::DecoderKind;
use sw_demo_commands::gates::{Demo, SCRIPT, Starter};
use sw_demo_commands::{DemoHost as _, run};
use sw_demo_dongle::DemoPortwright;
use sw_devices::{DemoDevice, DemoMaker, DemoPort, HubPort, NoDevices};
use sw_devices_api::Hub as _;
use sw_script::stays;
use sw_script::{
    Args, Call, Checked, CommandKind, Fault, FaultKind, Go, Host, HostError, Language, Limits, MadeTrack, Op, Samples, Table, Value,
};
use sw_script_api::{
    NewScriptOwned, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _,
    ScriptsError,
};
use sw_session_api::{Session as _, Tapes as _};
use sw_session_host::host::Clock as _;
use sw_session_host::lock::locked;
use sw_session_host::{SystemClock, Threads};
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);

/// A language of one command a line: `read PATH`, `write PATH TEXT`, `call PATH TEXT` and `wait`.
struct Lines;

impl Lines {
    fn line(line: &str, host: &Arc<dyn Host>) -> Result<(), HostError> {
        let mut words = line.split(' ');
        let (verb, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default().to_owned());
        let text = Value::Text(words.collect::<Vec<_>>().join(" "));
        let op = match verb {
            "read" => Op::Read,
            "write" => Op::Write(text),
            "call" => Op::Call(Args::Positional(vec![text])),
            _ => return host.sleep(SessionSpan::new(3_600_000_000_000)),
        };
        let answer = host.call(&Call { path, op })?;
        host.print(&format!("{answer:?}"));
        Ok(())
    }
}

impl Language for Lines {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        text.lines().try_for_each(|line| Self::line(line, host)).map_err(|error| Fault {
            kind: if error == HostError::Stopped {
                FaultKind::Stopped
            } else {
                FaultKind::Script
            },
            at: None,
            message: error.to_string(),
        })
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
        Err(Fault {
            kind: FaultKind::Script,
            at: None,
            message: "no decoder".to_owned(),
        })
    }
}

/// Makes the demo's dongles and knows which still run.
#[derive(Default)]
struct Watched(Mutex<Vec<Weak<dyn DemoDevice>>>);

impl DemoMaker for Watched {
    fn start(&self) -> BoxFuture<'_, Result<Arc<dyn DemoDevice>, Error>> {
        Box::pin(async move {
            let device = DemoPortwright.start().await?;
            locked(&self.0).push(Arc::downgrade(&device));
            Ok(device)
        })
    }
}

impl Watched {
    fn made(&self) -> usize {
        locked(&self.0).len()
    }

    fn running(&self) -> usize {
        locked(&self.0).iter().filter(|device| device.strong_count() > 0).count()
    }
}

struct Bench {
    commands: Commands,
    dongles: Arc<Watched>,
}

impl Bench {
    fn new() -> Self {
        let dongles = Arc::new(Watched::default());
        Self {
            commands: commands(Arc::new(DemoPort::new(Arc::new(NoDevices), dongles.clone()))),
            dongles,
        }
    }

    /// What `text` as a script of the caller's session is started as.
    fn spec(&self, text: &str, used_as: ScriptUse) -> ScriptRunSpec {
        let (served, cx) = (self.commands.clone().served(), person());
        // a session takes a name once
        let before = block_on(served.scripts().list(&cx)).expect("readable").len();
        let script = block_on(served.scripts().create(&cx, new(format!("try {before}"), used_as, text))).expect("the script is kept");
        let revision = block_on(served.scripts().get(&cx, script)).expect("it is there").info.revision;
        ScriptRunSpec { script, revision, on: ScriptRunOn::Demo, seen: None }
    }

    fn start(&self, spec: ScriptRunSpec) -> Result<ScriptRunId, CallError<ScriptsError>> {
        block_on(run(&self.commands.process, &person(), spec))
    }

    /// How the program `text` ended on the demo, and what it printed.
    fn ran(&self, text: &str) -> (ScriptRunOwned, Vec<String>) {
        self.ended(self.spec(text, ScriptUse::Program))
    }

    /// How the run `spec` asks for ended, and what it printed.
    fn ended(&self, spec: ScriptRunSpec) -> (ScriptRunOwned, Vec<String>) {
        let run = self.start(spec).expect("it starts");
        let served = self.commands.clone().served();
        let ended = until("the run ends", || Some(self.status(run)).filter(|status| status.ended.is_some()));
        let page = block_on(served.scripts().output(&person(), run, Index::new(0), 50)).expect("the run is kept");
        (ended, page.lines.iter().map(|line| line.text.to_string()).collect())
    }

    fn status(&self, run: ScriptRunId) -> ScriptRunOwned {
        block_on(self.commands.clone().served().scripts().status(&person(), run)).expect("the caller's session has the run")
    }

    /// Everything the caller has open: the sessions, the tapes, the devices found and the roles with one.
    fn open(&self) -> [String; 4] {
        let (served, cx) = (self.commands.clone().served(), person());
        block_on(async {
            let session = served.session();
            [
                format!("{:?}", session.list(&cx).await.expect("readable")),
                format!("{:?}", session.tapes().list(&cx).await.expect("readable")),
                format!("{:?}", served.hub().devices(&cx).await.expect("readable")),
                format!("{:?}", served.hub().roles(&cx).await.expect("readable")),
            ]
        })
    }
}

/// The person of the caller's session, as who tries a script.
fn roman(bench: &Bench) -> Starter {
    let actors = bench.commands.process.actors.clone();
    Starter { id: actors.me(Connection::LOCAL).expect("the person").id, actors }
}

fn new(name: String, used_as: ScriptUse, text: &str) -> NewScriptOwned {
    let text = MaxLen::new(text.to_owned()).expect("a text");
    NewScriptOwned { name: MaxLen::new(name).expect("a name"), used_as, text }
}

/// The commands of an app whose devices come from `port`.
fn commands(port: Arc<dyn HubPort>) -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    commands.use_scripts(Arc::new(Lines), ScriptsSettings::default());
    commands.use_hub(port);
    commands
}

fn person() -> CallContext {
    CallContext::local()
}

/// What `look` gives, once it does: `what` comes in time.
#[track_caller]
fn until<T>(what: &str, look: impl Fn() -> Option<T>) -> T {
    let from = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(from.elapsed() < WAIT_MAX, "{what} in time");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_script_on_the_demo_drives_its_own_dongle_and_nothing_of_the_callers() {
    let bench = Bench::new();
    // the dongle starts with an offer to the phone on its plug
    let text = "write devices.pw0.plug.pd.source Off\nread devices.pw0.plug.pd.source\ncall session.new mine";
    let spec = bench.spec(text, ScriptUse::Program);
    // with the script in it: a new one makes the session unsaved
    let before = bench.open();
    let (ended, lines) = bench.ended(spec);
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "without its list seen: {lines:?}");
    assert_eq!(lines.len(), 3, "each command answered: {lines:?}");
    assert!(lines[1].contains("Off"), "the dongle took it: {lines:?}");
    assert_eq!(ended.actor, ended.started_by, "the caller's own name on it");
    assert_eq!(bench.open(), before, "no session, tape or device of the caller's moved");
    until("the demo closes after the run", || (bench.dongles.running() == 0).then_some(()));
}

#[test]
fn the_callers_session_lists_the_run_and_stops_it() {
    let bench = Bench::new();
    let run = bench.start(bench.spec("wait", ScriptUse::Program)).expect("it starts");
    let listed = block_on(bench.commands.clone().served().scripts().runs(&person())).expect("readable");
    let listed: Vec<_> = listed.iter().map(|status| status.run).collect();
    assert_eq!(listed, [run], "in the list of the caller's session");
    assert_eq!(bench.dongles.running(), 1, "its dongle runs");
    block_on(bench.commands.clone().served().scripts().stop(&person(), run)).expect("the caller stops it");
    let ended = until("the run ends", || Some(bench.status(run)).filter(|status| status.ended.is_some()));
    assert_eq!(ended.state, ScriptRunStateOwned::Stopped, "stopped, not failed");
    until("the demo closes after a stop", || (bench.dongles.running() == 0).then_some(()));
}

#[test]
fn a_command_that_opens_a_file_by_path_is_refused() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let file = scratch.path().join("there.wav");
    std::fs::write(&file, "not a sound").expect("a file");
    let bench = Bench::new();
    let (ended, lines) = bench.ran(&format!("call session.tapes.file_time {}", file.display()));
    let ScriptRunStateOwned::Failed { error } = &ended.state else {
        panic!("it read a file of this PC: {ended:?} {lines:?}");
    };
    assert!(error.message.contains("`session.tapes.file_time` is not known to stay in the demo"), "{error:?}");
}

#[test]
fn a_script_on_the_demo_is_refused_every_command_that_is_not_listed() {
    let bench = Bench::new();
    let demo = block_on(Demo::open(&*bench.commands.process, "roman", "try")).expect("the demo opens");
    let table = block_on(demo.api(roman(&bench)).table()).expect("the commands are known");
    let methods = table.iter().filter(|command| command.kind == CommandKind::Method && !command.is_of_device);
    let refused: Vec<&str> = methods.map(|command| command.path.as_str()).filter(|path| !stays::STAYS.contains(path)).collect();
    assert!(refused.contains(&"session.open"), "a project is a file: {refused:?}");
    for path in refused {
        let ids = table.find(path).expect("a command").ids;
        let answer = block_on(demo.apart(roman(&bench)).request(&person(), &ids, PathOp::Call(Vec::new())));
        let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(error.contains("not known to stay in the demo"), "`{path}`: {error}");
    }
}

#[test]
fn a_script_that_cannot_run_starts_no_demo() {
    let bench = Bench::new();
    let decoder = bench.start(bench.spec("wait", ScriptUse::Decoder)).expect_err("no program");
    assert!(matches!(decoder, CallError::Api(ScriptsError::NotAProgram)), "{decoder:?}");
    let spec = bench.spec("wait", ScriptUse::Program);
    let old = ScriptRunSpec { revision: ScriptRevision(spec.revision.0 + 1), ..spec };
    let changed = bench.start(old).expect_err("another revision");
    assert!(matches!(changed, CallError::Api(ScriptsError::Changed { .. })), "{changed:?}");
    assert_eq!(bench.dongles.made(), 0, "no dongle started");
}

#[test]
fn an_app_without_a_demo_dongle_says_so() {
    let dongles = Arc::new(Watched::default());
    let bench = Bench { commands: commands(Arc::new(NoDevices)), dongles };
    let error = bench.start(bench.spec("wait", ScriptUse::Program)).expect_err("there is no dongle");
    assert!(format!("{error:?}").contains("no demo dongle"), "{error:?}");
}

#[test]
fn a_stopped_or_departed_agents_script_does_nothing_more_on_the_demo() {
    let bench = Bench::new();
    let actors = bench.commands.process.actors.clone();
    let agent = Connection(5);
    let joining = Joining {
        name: "claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let id = actors.join(agent, &joining, SystemClock::new().now()).expect("the agent joins");
    let demo = block_on(Demo::open(&*bench.commands.process, "claude", "try")).expect("the demo opens");
    let api = demo.api(Starter { actors: actors.clone(), id });
    let table = block_on(api.table()).expect("the commands are known");
    let read = Call { path: "devices.pw0.plug.pd.source".to_owned(), op: Op::Read };
    let call = || block_on(api.call(&table, &read)).map_err(|error| error.to_string());
    actors.stop(Connection::LOCAL, Some(id)).expect("the person stops it");
    let stopped = call().expect_err("its agent is stopped");
    assert!(stopped.contains("was stopped or left"), "{stopped}");
    actors.resume(Connection::LOCAL, id).expect("the person lets it go on");
    call().expect("the agent is here");
    actors.leave(agent);
    call().expect_err("its agent left");
}

#[test]
fn a_demo_holds_no_more_memory_than_one_session_of_the_callers() {
    const MEMORY_MAX: u64 = 8 << 20;
    let bench = Bench::new();
    bench.commands.set_limits(crate::limits::Limits {
        memory_max: Count::new(MEMORY_MAX),
        ..crate::limits::Limits::default()
    });
    let demo = block_on(Demo::open(&*bench.commands.process, "roman", "try")).expect("the demo opens");
    let inside = demo.process.commands(SCRIPT);
    inside.use_scripts(Arc::new(Lines), ScriptsSettings::default());
    let (served, cx) = (inside.clone().served(), CallContext::local().with_connection(wire_weaver::ConnectionId(SCRIPT.0)));
    let made = (0..4).filter(|n| {
        // an empty session would only be replaced
        let script = new(format!("fill {n}"), ScriptUse::Program, "wait");
        block_on(served.scripts().create(&cx, script)).expect("the session takes it");
        block_on(served.session().new(&cx, MaxLen::new(format!("more {n}")).expect("a name"))).is_ok()
    });
    assert_eq!(made.count(), 1, "one beside the first, then no more");
    let open = block_on(served.session().list(&cx)).expect("readable").len();
    let each = locked(&demo.process.limits).memory_max.get();
    assert!(
        each * u64::try_from(open).expect("a few") <= MEMORY_MAX,
        "{open} sessions of {each} bytes in a session of {MEMORY_MAX}"
    );
}

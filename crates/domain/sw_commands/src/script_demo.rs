//! A script tried on the demo (SCR-1): on a session of its own with a pretend dongle, apart from everything the caller
//! has open.
//!
//! The session is a [Commands] of its own: its actors, its tapes in RAM, no folder, no hub and no other device. So
//! nothing the script does reaches the caller's tapes, devices or files, and it needs no list to be seen. A command
//! that leaves the process all the same, as it takes a file by path, is refused ([LEAVES]). The run itself is one of
//! the caller's session, which lists, follows and stops it.

use crate::calls::connection;
use crate::host::Clock;
use crate::lock::locked;
use crate::process::Process;
use crate::scripts::{Told, actor_name};
use crate::{Commands, Limits, Served, demo_dongle};
use core::num::NonZeroUsize;
use std::sync::Arc;
use sw_actors::{Actors, Connection, Settings, Trust};
use sw_api::ScopewrightByPath;
use sw_api_types::{ActorId, ActorKind, SessionTime};
use sw_devices::DemoDevice;
use sw_script::{Api, AtEnd, Limits as RunLimits, NewRun, RunOf, StartError, Started, Time, check};
use sw_script_api::{ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptTextOwned, ScriptUse, ScriptsError};
use sw_session_api::ChangeKind;
use sw_settings::SessionSettings;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_self::ApiBundleOwned;
use ww_si::Count;

/// The role of the pretend dongle, the first one a real dongle gets: a script written for `pw0` runs unchanged.
const ROLE: &str = "pw0";
/// The script's connection in the demo's own session, where nobody else is but the person at the local one.
const SCRIPT: Connection = Connection(1);
/// The name of the task that moves the dongle's time on.
const CLOCK_TASK: &str = "sw-script-demo";

/// Most sessions open in a demo: its first, and one the script makes. They share the memory of one of the caller's.
const SESSIONS_MAX: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);

/// The commands that leave the demo: they read, write or list files of this PC, open a program, or go to the network.
/// One that ends an area stands for all below it. Most would be refused for want of a folder; the ones under `tapes`
/// read any path.
const LEAVES: &[&str] = &[
    "hub.discover",
    "layouts.delete",
    "layouts.export",
    "layouts.import",
    "layouts.rename",
    "layouts.replace",
    "layouts.save",
    "library.i2c_list",
    "library.i2c_lists",
    "library.save_i2c_list",
    "picture.save",
    "session.compare",
    "session.discard_untitled",
    "session.exports.start",
    "session.open",
    "session.open_projects_folder",
    "session.project.rename",
    "session.project.save",
    "session.project.save_as",
    "session.project.spill",
    "session.tapes.file_time",
    "session.tapes.onto_tracks",
    "session.tapes.open_file",
    "session.tapes.open_file_onto",
    "session.tapes.open_sound",
    "updates",
];

/// Whether the command at `path` leaves the demo.
fn leaves(path: &str) -> bool {
    LEAVES
        .iter()
        .any(|left| path.strip_prefix(left).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
}

/// The process's clock as the run waits on it.
struct DemoTime(Arc<dyn Clock>);

impl Time for DemoTime {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// Who tries the script: once the person stopped them, or they left, their script does nothing more on the demo either.
struct Starter {
    /// The actors of the caller's process; the demo has its own.
    actors: Arc<Actors>,
    id: ActorId,
}

impl Starter {
    fn is_here(&self) -> bool {
        let Some(who) = self.actors.get(self.id) else { return false };
        // a person's run goes on without them, as on the session
        !who.stopped && (who.kind == ActorKind::Person || self.actors.list().iter().any(|here| here.id == who.id))
    }
}

/// The commands by path without those that leave the demo, for as long as its starter is here.
struct Apart<B> {
    root: B,
    starter: Starter,
}

impl<B: ByPath> ByPath for Apart<B> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.root.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if !self.starter.is_here() {
            return Box::pin(core::future::ready(Err(Error::denied("whoever started the script was stopped or left"))));
        }
        match self.root.api().and_then(|api| named(&api, path)) {
            Some(name) if leaves(&name) => {
                let refused = Error::denied(format!("`{name}` leaves the demo: a script tried there reaches no file and no network"));
                Box::pin(core::future::ready(Err(refused)))
            }
            // a device's command has no name in this model: only the pretend dongle is there
            _ => self.root.request(cx, path, op),
        }
    }
}

/// The dotted path of the item `ids` name in `api`; `None` for one below a device, and for none at all.
// spirit-level: allow(exact-units-plain-number) the ids of a wire_weaver path, which mixes items and indices
fn named(api: &ApiBundleOwned, ids: &[u32]) -> Option<String> {
    let chain = api.item_chain(ids)?;
    let names: Vec<&str> = chain.iter().map(|(item, _)| item.ident.as_str()).collect();
    Some(names.join("."))
}

/// The demo's session with the script on it; dropping it closes the session and ends the dongle.
struct Demo {
    /// The commands, called as the script.
    commands: Commands,
    /// The dongle: its clock ends with it.
    _device: Arc<dyn DemoDevice>,
}

impl Drop for Demo {
    fn drop(&mut self) {
        self.commands.process.actors.leave(self.commands.caller);
        // what the script left recording holds its session, so the end is asked for
        self.commands.quit();
    }
}

/// The limits of each session of a demo: the caller's, their memory shared by all the sessions a demo may open.
fn limits(process: &Process) -> Limits {
    let own = *locked(&process.limits);
    let sessions = u64::try_from(SESSIONS_MAX.get()).unwrap_or(u64::MAX);
    Limits { memory_max: Count::new(own.memory_max.get() / sessions), ..own }
}

impl Demo {
    /// A new session with a dongle of its own, for the script `script` of the actor `caller`.
    async fn open(process: &Arc<Process>, caller: &str, script: &str) -> Result<Self, Error> {
        let port = locked(&process.hub).clone();
        let device = match port {
            Some(port) => port.demo_apart().await?,
            None => None,
        };
        let device = device.ok_or_else(|| Error::unavailable("this app has no demo dongle to try a script on"))?;
        let (clock, tasks) = (process.clock.clone(), process.tasks.clone());
        let now = clock.now();
        let not_open = |why: String| Error::unavailable(format!("the demo's session did not open: {why}"));
        let actors = Arc::new(Actors::new(caller, Settings::default(), now).map_err(|error| not_open(error.to_string()))?);
        let mut commands = Commands::within(actors.clone(), clock.clone(), tasks.clone(), process.record, limits(process))
            .map_err(|error| not_open(error.to_string()))?;
        commands.use_session_settings(SessionSettings { open_max: SESSIONS_MAX, ..*locked(&process.tape_settings) });
        commands.caller = SCRIPT;
        // from here on a failure closes the session as it drops
        let demo = Self { commands, _device: device.clone() };
        demo.commands.mount(ROLE, device.api()).map_err(|error| not_open(error.to_string()))?;
        actors
            .join_script(SCRIPT, Connection::LOCAL, (script, Trust::Every), now)
            .map_err(|error| not_open(error.to_string()))?;
        tasks
            .spawn(CLOCK_TASK, Box::pin(demo_dongle::run(clock, Arc::downgrade(&device))))
            .map_err(|error| Error::unavailable(format!("the demo's dongle did not start: {error}")))?;
        Ok(demo)
    }

    /// The commands by path, as the script `starter` tries reaches them.
    fn api(&self, starter: Starter) -> Api {
        let root = ScopewrightByPath::<Served>::new(self.commands.clone().served()).with_api(crate::api());
        Api::new(Arc::new(Apart { root, starter }), self.commands.caller())
    }
}

/// Runs the script `spec` names on the demo, for the caller of `cx`: in the list of the caller's session, on a session
/// of its own that closes once the run ended. It asks for no list to be seen, as it touches nothing real.
pub(crate) async fn run(process: &Arc<Process>, cx: &CallContext, spec: ScriptRunSpec) -> Result<ScriptRunId, CallError<ScriptsError>> {
    let no_language = || Error::unavailable("this app runs no scripts: it has no language for them");
    let language = process.scripts.language().ok_or_else(no_language)?;
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    if process.actors.acts_for(me.id).is_some() {
        return Err(Error::denied("a script starts no other script").into());
    }
    let session = process.with_sessions(|sessions| sessions.id_of(connection(cx)));
    let text = process.scripts.script(session, spec.script).ok_or(CallError::Api(ScriptsError::UnknownScript))?;
    runnable(&text, &spec).map_err(CallError::Api)?;

    let demo = Demo::open(process, &me.name, actor_name(&text.info.name)).await?;
    let api = demo.api(Starter { actors: process.actors.clone(), id: me.id });
    let table = api.table().await?;
    let mut checked = language.check(&text.text, text.info.used_as, &table);
    check::common(&text.text, text.info.used_as, &mut checked);
    if let Some(error) = check::first_error(&checked) {
        return Err(CallError::Api(ScriptsError::Faulty { at: error.at }));
    }
    let new = NewRun {
        of: RunOf {
            session,
            script: spec.script,
            revision: spec.revision,
            used_as: text.info.used_as,
            // the caller's session knows no actor of the demo's
            actor: me.id,
            started_by: me.id,
            on: ScriptRunOn::Demo,
        },
        text: text.text.to_string(),
        language,
        api,
        table: Arc::new(table),
        time: Arc::new(DemoTime(process.clock.clone())),
        limits: RunLimits::default(),
        // the dongle goes with the session: the list tells what the script would leave on at a real one
        at_end: AtEnd::ListLeftOn,
        output_folder: process.script_output(),
        keep: Box::new((demo, Told::new(process, session))),
    };
    match process.scripts.runs.start(new) {
        Ok(Started(run)) => {
            process.session(cx).note(ChangeKind::Scripts);
            Ok(run)
        }
        Err(StartError::Full) => Err(CallError::Api(ScriptsError::Runs)),
        Err(error @ StartError::Thread(_)) => Err(Error::unavailable(error.to_string()).into()),
    }
}

/// Whether `text` is the program `spec` asks for, at the revision it names.
fn runnable(text: &ScriptTextOwned, spec: &ScriptRunSpec) -> Result<(), ScriptsError> {
    if text.info.used_as != ScriptUse::Program {
        return Err(ScriptsError::NotAProgram);
    }
    if text.info.revision != spec.revision {
        return Err(ScriptsError::Changed { now: text.info.revision });
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{Demo, LEAVES, Starter, leaves, run};
    use crate::host::Clock as _;
    use crate::lock::locked;
    use crate::{Commands, SystemClock, Threads};
    use futures_lite::future::block_on;
    use std::sync::{Arc, Mutex, Weak};
    use std::time::{Duration, Instant};
    use sw_actors::{Actors, Connection, Joining, Settings};
    use sw_api::Scopewright as _;
    use sw_api_types::{ActorKind, Face, SessionSpan};
    use sw_decode_api::DecoderKind;
    use sw_demo_dongle::DemoPortwright;
    use sw_devices::{DemoDevice, DemoMaker, DemoPort, HubPort, NoDevices};
    use sw_devices_api::Hub as _;
    use sw_script::{Args, Call, Checked, Fault, FaultKind, Go, Host, HostError, Language, Limits, MadeTrack, Op, Samples, Table, Value};
    use sw_script_api::{
        NewScriptOwned, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned, ScriptUse,
        Scripts as _, ScriptsError,
    };
    use sw_session_api::{Session as _, Tapes as _};
    use sw_settings::ScriptsSettings;
    use wire_weaver::CallContext;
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

        fn decoder(
            &self,
            _name: &str,
            _text: &str,
            _limits: &Limits,
            _go: Arc<dyn Fn() -> Go + Send + Sync>,
        ) -> Result<DecoderKind, Fault> {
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
            ScriptRunSpec { script, revision, on: ScriptRunOn::Demo, seen: false }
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
        assert!(error.message.contains("`session.tapes.file_time` leaves the demo"), "{error:?}");
    }

    #[test]
    fn every_command_that_takes_a_path_leaves_the_demo_and_each_name_is_a_command() {
        let bench = Bench::new();
        let demo = block_on(Demo::open(&bench.commands.process, "roman", "try")).expect("the demo opens");
        let actors = bench.commands.process.actors.clone();
        let starter = Starter { id: actors.me(Connection::LOCAL).expect("the person").id, actors };
        let table = block_on(demo.api(starter).table()).expect("the commands are known");
        let paths: Vec<&str> = table.iter().map(|command| command.path.as_str()).collect();
        for name in LEAVES {
            let named = paths.iter().any(|path| path == name || path.starts_with(&format!("{name}.")));
            assert!(named, "`{name}` names no command any more");
        }
        let open: Vec<&str> = table
            .iter()
            .filter(|command| command.args().contains(&"path") && !leaves(&command.path))
            .map(|command| command.path.as_str())
            .collect();
        assert_eq!(open, [""; 0], "a command that takes a path is in LEAVES");
        assert!(!leaves("session.opened"), "a longer name is another command");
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
        let joining = Joining { name: "claude", kind: ActorKind::Agent, face: Face::Mcp, client: None };
        let id = actors.join(agent, &joining, SystemClock::new().now()).expect("the agent joins");
        let demo = block_on(Demo::open(&bench.commands.process, "claude", "try")).expect("the demo opens");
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
        bench.commands.set_limits(crate::Limits { memory_max: Count::new(MEMORY_MAX), ..crate::Limits::default() });
        let demo = block_on(Demo::open(&bench.commands.process, "roman", "try")).expect("the demo opens");
        let (served, cx) = (demo.commands.clone().served(), person());
        let made = (0..4).filter(|n| {
            // an empty session would only be replaced
            let script = new(format!("fill {n}"), ScriptUse::Program, "wait");
            block_on(served.scripts().create(&cx, script)).expect("the session takes it");
            block_on(served.session().new(&cx, MaxLen::new(format!("more {n}")).expect("a name"))).is_ok()
        });
        assert_eq!(made.count(), 1, "one beside the first, then no more");
        let open = block_on(served.session().list(&cx)).expect("readable").len();
        let each = locked(&demo.commands.process.limits).memory_max.get();
        assert!(each * u64::try_from(open).expect("a few") <= MEMORY_MAX, "{open} sessions of {each} bytes in a session of {MEMORY_MAX}");
    }
}

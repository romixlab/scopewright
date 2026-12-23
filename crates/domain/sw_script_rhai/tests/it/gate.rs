//! A program through the app's own command API and its gate, at Portwright's mock.

use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Connection, Joining, Settings, actor_id};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, ActorKind, AnswerOwned, Face, SessionTime, TimeRange};
use sw_commands::{Clock as _, Commands, Served, SystemClock, Threads};
use sw_mock_portwright::MockPortwright;
use sw_script_api::{
    NewScriptOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _, ScriptsError,
};
use sw_script_rhai::Rhai;
use sw_settings::ScriptsSettings;
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};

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

struct Bench {
    served: Served,
    mock: MockPortwright,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let agent = Joining {
            name: "claude-code",
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: None,
        };
        actors.join(AGENT, &agent, clock.now()).expect("the agent joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
        commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        let mock = MockPortwright::start();
        commands.mount("pw0", mock.api()).expect("pw0 is a role");
        Self { served: commands.served(), mock }
    }

    /// Runs `text` as the caller of `cx`, who saw its list when `seen`.
    fn start(&self, cx: &CallContext, text: &str, seen: bool) -> Result<ScriptRunId, CallError<ScriptsError>> {
        block_on(async {
            let new = NewScriptOwned {
                name: MaxLen::new("switch".to_owned()).expect("a name"),
                used_as: ScriptUse::Program,
                text: MaxLen::new(text.to_owned()).expect("a text"),
            };
            let script = self.served.scripts().create(cx, new).await?;
            let revision = self.served.scripts().get(cx, script).await?.info.revision;
            self.served
                .scripts()
                .run(cx, ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen })
                .await
        })
    }

    /// How `run` ended.
    fn ended(&self, run: ScriptRunId) -> ScriptRunOwned {
        self.until(|| {
            let status = block_on(self.served.scripts().status(&person(), run)).expect("the run is kept");
            status.ended.is_some().then_some(status)
        })
    }

    /// What `look` gives, once it does.
    #[track_caller]
    fn until<T>(&self, look: impl Fn() -> Option<T>) -> T {
        let from = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(from.elapsed() < WAIT_MAX, "it comes in time");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn lines(&self, run: ScriptRunId) -> Vec<String> {
        let page = block_on(self.served.scripts().output(&person(), run, Index::new(0), 100)).expect("the run is kept");
        page.lines.iter().map(|line| line.text.to_string()).collect()
    }

    /// Who made each act and its command, oldest first.
    fn acts(&self) -> Vec<(ActorId, String)> {
        let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
        let acts = block_on(self.served.actors().acts(&person(), all, None, 200)).expect("readable");
        acts.iter().map(|act| (act.actor, act.path.to_string())).collect()
    }
}

fn person() -> CallContext {
    CallContext::local()
}

fn agent() -> CallContext {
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
    let bench = Bench::new();
    let run = bench
        .start(&agent(), r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };"##, true)
        .expect("it starts");
    let filter = ApprovalFilter { actor: None, pending: true };
    let asked = bench.until(|| {
        let status = block_on(bench.served.scripts().status(&person(), run)).expect("the run is kept");
        assert!(status.ended.is_none(), "it asks first: {status:?}");
        let pending = block_on(bench.served.actors().approvals(&person(), filter.clone())).expect("readable");
        pending.iter().next().cloned()
    });
    assert_eq!(asked.path.as_str(), "devices.pw0.plug.vbus_mode");
    assert_ne!(asked.actor, actor_id("roman"));
    block_on(bench.served.actors().answer(
        &person(),
        asked.id,
        AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("a reason") },
    ))
    .expect("the person answers");
    let ended = bench.ended(run);
    assert!(matches!(ended.state, ScriptRunStateOwned::Failed { .. }), "{ended:?}");
    assert_eq!(bench.mock.look(|state| format!("{:?}", state.plug_vbus_mode)), "ForceOff");
}

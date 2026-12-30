//! A script on a device that guards its outputs itself (SCR-10): the app arms the levels the script writes. The device
//! writes the values its own API declares when the app dies or hangs, and the app writes the script's closing values
//! however the script ends. The device is the simulated bench supply, behind a real hub.
#![cfg(target_os = "linux")]

use eventfull_audio_in::{FakeEndpoint, FakeInput};
use futures_lite::StreamExt as _;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_commands::{Commands, Served};
use sw_demo_dongle::DemoPortwright;
use sw_devices::{DemoPort, HubAt, HubPort as _, Listing, SoundPort, WwHub};
use sw_hub_testkit::{ANSWER_MAX, End, Ended, SupplyHub, SupplyKind, Voltage};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned,
    ScriptUse, Scripts as _,
};
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::ItemStream;
use ww_api::prelude::MaxLen;

use crate::scripts_run::worker_beside;

/// Declares a limit of 1 V and the output off, switches channel 0 on at 5 V, and goes on as `rest` says.
fn switches(rest: &str) -> String {
    format!(
        r#"safe(#{{ "bench.channel[0].voltage_limit": q("1 V"), "bench.channel[0].output_on": false }});
bench.channel[0].voltage_limit = q("5 V");
bench.channel[0].current_limit = q("1 A");
bench.channel[0].output_on = true;
print("on");
{rest}"#
    )
}

const WAITS: &str = r#"sleep(q("1 h"));"#;

/// Declares only a limit of 1 V, which the supply refuses while the output is on, and leaves it on at 5 V.
const DECLARES_A_VALUE_THE_SUPPLY_REFUSES: &str = r#"safe(#{ "bench.channel[0].voltage_limit": q("1 V") });
bench.channel[0].voltage_limit = q("5 V");
bench.channel[0].current_limit = q("1 A");
bench.channel[0].output_on = true;"#;

/// The app: a session on the hub at a socket, the supply open as `bench`.
struct App {
    served: Served,
}

/// A run and what it tells.
struct Followed {
    run: ScriptRunId,
    events: ItemStream<ScriptRunEventOwned>,
    lines: Vec<String>,
}

impl App {
    async fn start(socket: PathBuf, key: &str) -> Self {
        worker_beside();
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.use_scripts(Arc::new(Processes::beside_the_app(Arc::new(Rhai))), ScriptsSettings::default());
        let hub = Arc::new(WwHub::new(HubAt::Socket { path: socket, answer_max: ANSWER_MAX }).expect("the port's runtime"));
        // the ports the app puts around its hub: each passes an arming on
        let cards = Arc::new(FakeInput::new(FakeEndpoint::umc202hd()));
        let port = Arc::new(DemoPort::new(Arc::new(SoundPort::new(hub, cards)), Arc::new(DemoPortwright)));
        let (tell, mut lists) = watch::channel(Vec::new());
        port.follow(Arc::new(move |listing: Option<&Listing>| {
            tell.send_replace(listing.into_iter().flat_map(|listing| &listing.found).map(|found| found.key.clone()).collect());
        }));
        commands.use_hub(port.clone());
        // the hub lists a device of a test's process once it was opened
        port.open(key).await.expect("the hub has the supply");
        lists
            .wait_for(|keys| keys.iter().any(|listed| listed == key))
            .await
            .expect("the port tells while it lives");
        let app = Self { served: commands.served() };
        let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new("bench".to_owned()).expect("short")));
        let key = DeviceKeyOwned(MaxLen::new(key.to_owned()).expect("short"));
        app.served.hub().bind(&cx, role.clone(), key).await.expect("the hub has the supply");
        app.served.hub().connect(&cx, role).await.expect("the supply opens");
        app
    }

    /// Makes a script of `text` and checks it.
    async fn checked(&self, text: &str) -> (ScriptRunSpec, CheckReportOwned) {
        let (cx, scripts) = (CallContext::local(), self.served.scripts());
        let new = NewScriptOwned {
            // each name once in a project
            name: MaxLen::new(format!("switches {}", scripts.list(&cx).await.expect("they are listed").len())).expect("a name"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(text.to_owned()).expect("a text"),
        };
        let script = scripts.create(&cx, new).await.expect("it is made");
        let report = scripts.check(&cx, script).await.expect("it is checked");
        let spec = ScriptRunSpec {
            script,
            revision: report.revision,
            on: ScriptRunOn::Session,
            seen: Some(report.list),
        };
        (spec, report)
    }

    async fn runs(&self, text: &str) -> Followed {
        let (cx, scripts) = (CallContext::local(), self.served.scripts());
        let (spec, report) = self.checked(text).await;
        let run = scripts.run(&cx, spec).await.unwrap_or_else(|error| panic!("{error:?}: {:?}", report.findings));
        let ((), events) = scripts.follow(&cx, run).await.expect("answered").expect("the run is known");
        Followed { run, events, lines: Vec::new() }
    }

    async fn stop(&self, run: ScriptRunId) {
        self.served.scripts().stop(&CallContext::local(), run).await.expect("the run is known");
    }
}

impl Followed {
    /// The next event; a line is noted.
    async fn next(&mut self) -> ScriptRunEventOwned {
        let event = self.events.next().await.expect("a run ends with its state").expect("the events come");
        if let ScriptRunEventOwned::Printed(line) = &event {
            self.lines.push(line.text.to_string());
        }
        event
    }

    /// Waits until the script printed `on`.
    async fn on(&mut self) {
        while !self.lines.iter().any(|line| line == "on") {
            if let ScriptRunEventOwned::Info(ScriptRunOwned { ended: Some(_), state, .. }) = self.next().await {
                panic!("it ended before: {state:?}, {:?}", self.lines);
            }
        }
    }

    /// The run once it has a level armed, or has none any more.
    async fn guarded(&mut self, is_guarded: bool) -> ScriptRunOwned {
        loop {
            if let ScriptRunEventOwned::Info(info) = self.next().await
                && info.guarded.is_some() == is_guarded
            {
                return info;
            }
        }
    }

    /// The run at its end.
    async fn ended(&mut self) -> ScriptRunOwned {
        loop {
            if let ScriptRunEventOwned::Info(info) = self.next().await
                && info.ended.is_some()
            {
                return info;
            }
        }
    }

    fn has_line(&self, words: &str) -> bool {
        self.lines.iter().any(|line| line.contains(words))
    }
}

/// Why `run` failed.
#[track_caller]
fn failure(run: &ScriptRunOwned) -> String {
    match &run.state {
        ScriptRunStateOwned::Failed { error } => error.message.to_string(),
        state => panic!("{state:?} instead of a failure"),
    }
}

fn millivolts(output: sw_hub_testkit::Output) -> (bool, u16) {
    (output.is_on, output.voltage_limit.get())
}

/// Off, at the limit the script declares: the app set it.
const SAFE: (bool, u16) = (false, 1_000);
/// Off, at the limit the script set last: the supply did it alone, whose API declares only the output off.
const OWN: (bool, u16) = (false, 5_000);
/// As the script switched it.
const ON: (bool, u16) = (true, 5_000);

/// The app in a process of its own, killed with this value at the latest.
struct AppProcess(Child);

impl Drop for AppProcess {
    fn drop(&mut self) {
        // killed already: nothing to do
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

impl AppProcess {
    /// Starts it on `hub`; `then` is what it does after the script switched the output on. Returns once it did that.
    fn start(hub: &SupplyHub, then: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "script_arm::the_app_another_test_kills", "--ignored", "--nocapture"])
            .env(SOCKET, hub.socket())
            .env(KEY, hub.key())
            .env(THEN, then)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("it starts");
        let mut lines = BufReader::new(child.stdout.take().expect("it is piped")).lines();
        let is_ready = lines.any(|line| line.expect("text").ends_with(READY));
        let app = Self(child);
        assert!(is_ready, "the app got the output on");
        app
    }

    /// Stops the whole process where it is, as one that hangs: its connections stay open.
    fn hangs(&self) {
        let stopped = Command::new("kill").args(["-STOP", &self.0.id().to_string()]).status().expect("`kill` is there");
        assert!(stopped.success(), "{stopped}");
    }
}

const SOCKET: &str = "SW_TEST_ARM_SOCKET";
const KEY: &str = "SW_TEST_ARM_KEY";
const THEN: &str = "SW_TEST_ARM_THEN";
const LEAVES: &str = "leaves";
const READY: &str = "the output is on";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "the app that other tests start as a process and kill"]
async fn the_app_another_test_kills() {
    let of = |name| std::env::var(name).expect("the test that starts it says it");
    let app = App::start(of(SOCKET).into(), &of(KEY)).await;
    let mut run = app.runs(&switches(WAITS)).await;
    run.on().await;
    if of(THEN) == LEAVES {
        let left = app.served.scripts().leave_unguarded(&CallContext::local(), run.run).await;
        left.expect("a person may, and the supply allows it");
    }
    println!("{READY}");
    run.ended().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_device_sets_its_declared_values_when_the_app_is_killed() {
    let hub = SupplyHub::start("arm-killed", SupplyKind::Arms);
    let app = AppProcess::start(&hub, "");
    assert_eq!(millivolts(hub.output(0).await), ON);
    drop(app);
    assert_eq!(millivolts(hub.off(0).await), OWN, "the script's own limit is the app's to set, and the app is dead");
    assert!(matches!(hub.last_end(0).await, Some(Ended::Lost | Ended::TimeOver)));
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_device_sets_its_declared_values_when_the_app_hangs_until_the_time_is_over() {
    let hub = SupplyHub::start("arm-hangs", SupplyKind::Arms);
    let app = AppProcess::start(&hub, "");
    assert_eq!(millivolts(hub.output(0).await), ON);
    app.hangs();
    assert_eq!(millivolts(hub.off(0).await), OWN);
    assert_eq!(hub.last_end(0).await, Some(Ended::TimeOver), "nobody but the supply knew of it");
    drop(app);
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outputs_a_person_left_stay_on_when_the_app_is_killed() {
    let hub = SupplyHub::start("arm-left", SupplyKind::Arms);
    drop(AppProcess::start(&hub, LEAVES));
    assert_eq!(hub.last_end(0).await, Some(Ended::Left));
    // nobody has the channel armed any more: another program arms it at once
    let program = hub.program().await;
    let armed = program.channel(0).arm("other").send().await.expect("it is free");
    assert_eq!(millivolts(hub.output(0).await), ON);
    armed.disarm(End::Closed).send().await.expect("it ends");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_that_ends_gives_the_level_back_at_its_values() {
    let hub = SupplyHub::start("arm-ends", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let program = hub.program().await;
    // it goes on once the test saw the level armed, told by the channel nobody has
    let mut run = app
        .runs(&switches("while bench.channel[1].voltage_limit == q(\"0 V\") { sleep(q(\"5 ms\")); }"))
        .await;
    let armed = run.guarded(true).await.guarded.expect("it has a level armed");
    assert_eq!(armed.levels.iter().map(|level| level.as_str()).collect::<Vec<_>>(), ["bench.channel[0]"]);
    assert_eq!(armed.no_leave, None, "the supply allows it");
    run.on().await;
    let voltage = Voltage::bounded(1_000);
    program.channel(1).write_voltage_limit(voltage).write().await.expect("nobody has it armed");
    let ended = run.ended().await;
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{:?}", run.lines);
    let left: Vec<_> = ended.left_on.iter().map(|left| left.path.as_str()).collect();
    assert_eq!(left, ["devices.bench.channel[0].current_limit"], "the one without a safe value");
    assert_eq!(millivolts(hub.output(0).await), SAFE);
    program.channel(0).arm("other").send().await.expect("the script's arming ended");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_sets_the_closing_values_however_the_script_ends() {
    let hub = SupplyHub::start("arm-each-end", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    for (how, rest, is_stopped) in [
        ("done", "", false),
        ("failed", r#"throw "no more";"#, false),
        ("stopped as it waits", WAITS, true),
        ("stopped as it hangs", "loop { }", true),
    ] {
        let mut run = app.runs(&switches(rest)).await;
        run.on().await;
        if is_stopped {
            app.stop(run.run).await;
        }
        let ended = run.ended().await;
        let is_done = ended.state == ScriptRunStateOwned::Done;
        assert_eq!(is_done, how == "done", "{how}: {:?}", ended.state);
        assert_eq!(millivolts(hub.output(0).await), SAFE, "{how}: {:?}", run.lines);
        assert_eq!(hub.last_end(0).await, Some(Ended::Closed), "{how}: the app disarmed it");
    }
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closing_value_the_device_would_not_set_itself_is_told_before_anything_is_switched_on() {
    let hub = SupplyHub::start("arm-differs", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(&switches("")).await;
    run.on().await;
    let own = "if Scopewright itself stops, the device does not set `devices.bench.channel[0].voltage_limit` by itself";
    let told = run.lines.iter().position(|line| line.contains(own));
    let on = run.lines.iter().position(|line| line == "on");
    assert!(told.is_some_and(|told| Some(told) < on), "{:?}", run.lines);
    assert!(
        !run.lines.iter().any(|line| line.contains("output_on`")),
        "the supply sets the same: {:?}",
        run.lines
    );
    assert_eq!(run.ended().await.state, ScriptRunStateOwned::Done, "{:?}", run.lines);
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_the_property_does_not_take_stops_the_script_before_it_writes() {
    let hub = SupplyHub::start("arm-no-value", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let text = switches(WAITS).replacen(r#"q("1 V")"#, r#"q("1 A")"#, 1);
    let (spec, report) = app.checked(&text).await;
    assert!(!report.findings.is_empty(), "the check says so before the start");
    let refused = app.served.scripts().run(&CallContext::local(), spec).await;
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(millivolts(hub.output(0).await), (false, 0), "nothing was written");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closing_value_the_device_refuses_is_told_and_the_device_sets_its_own() {
    let hub = SupplyHub::start("arm-refused", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(DECLARES_A_VALUE_THE_SUPPLY_REFUSES).await;
    run.ended().await;
    let is_told = |line: &String| line.contains("voltage_limit`") && line.contains("turn it off first");
    assert!(run.lines.iter().any(is_told), "the property and the device's reason: {:?}", run.lines);
    assert_eq!(millivolts(hub.off(0).await), OWN, "the level ended as lost");
    assert_eq!(hub.last_end(0).await, Some(Ended::Lost));
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn on_a_device_that_arms_nothing_the_script_runs_and_says_that_nothing_guards_it() {
    for (name, kind) in [("arm-holds-only", SupplyKind::HoldsOnly), ("arm-older", SupplyKind::Neither)] {
        let hub = SupplyHub::start(name, kind);
        let app = App::start(hub.socket(), hub.key()).await;
        let mut run = app.runs(&switches("")).await;
        let ended = run.ended().await;
        assert_eq!(ended.state, ScriptRunStateOwned::Done, "{name}: {:?}", run.lines);
        let told = run.lines.iter().filter(|line| line.contains("does not guard its outputs itself")).count();
        assert_eq!(told, 1, "{name}, once: {:?}", run.lines);
        assert_eq!(millivolts(hub.output(0).await), SAFE, "{name}: the app sets them");
        hub.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_level_another_program_has_armed_is_not_written() {
    let hub = SupplyHub::start("arm-in-use", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let program = hub.program().await;
    let _armed = program.channel(0).arm("soak test").auto_ping().send().await.expect("it is free");
    let mut run = app.runs(&switches(WAITS)).await;
    let why = failure(&run.ended().await);
    assert!(why.contains("bench.channel[0]"), "the level: {why}");
    assert!(why.contains("soak test"), "who has it: {why}");
    assert_eq!(millivolts(hub.output(0).await), (false, 0), "nothing was written");
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ping_that_gets_lost_within_the_time_changes_nothing() {
    let hub = SupplyHub::start("arm-within", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(&switches(WAITS)).await;
    run.on().await;
    let after = hub.loses_a_ping();
    let program = hub.program().await;
    while after.load(Ordering::SeqCst) == 0 {
        assert!(program.channel(0).read_output_on().read().await.expect("the supply answers"), "{:?}", run.lines);
    }
    assert_eq!(millivolts(hub.output(0).await), ON);
    app.stop(run.run).await;
    assert_eq!(run.ended().await.state, ScriptRunStateOwned::Stopped, "{:?}", run.lines);
    assert_eq!(millivolts(hub.output(0).await), SAFE);
    hub.stop().await;
}

const LOST: &str = "`bench.channel[0]` is no longer armed";

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_lost_beyond_the_time_ends_the_script_with_the_reason() {
    let hub = SupplyHub::start("arm-beyond", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(&switches(WAITS)).await;
    run.on().await;
    hub.is_out_of_reach(true);
    let why = failure(&run.ended().await);
    assert!(why.contains(LOST), "{why}");
    assert!(run.has_line(LOST), "the person sees it too: {:?}", run.lines);
    let unset = "`devices.bench.channel[0].voltage_limit` could not be set to its safe value";
    assert!(run.has_line(unset), "the app could not reach it: {:?}", run.lines);
    hub.is_out_of_reach(false);
    assert_eq!(millivolts(hub.off(0).await), OWN, "the device did it");
    // the level is free for the next run
    let mut next = app.runs(&switches("")).await;
    let ended = next.ended().await;
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{:?}", next.lines);
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn once_the_time_is_over_the_script_ends_and_the_app_sets_what_the_device_did_not() {
    let hub = SupplyHub::start("arm-over", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(&switches(WAITS)).await;
    run.on().await;
    hub.loses_the_pings();
    let why = failure(&run.ended().await);
    assert!(why.contains(LOST) && why.contains("ping"), "{why}");
    assert_eq!(millivolts(hub.output(0).await), SAFE, "{:?}", run.lines);
    hub.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_disarms_the_level_stops_the_script_with_that_reason() {
    let hub = SupplyHub::start("arm-person", SupplyKind::Arms);
    let app = App::start(hub.socket(), hub.key()).await;
    let mut run = app.runs(&switches(WAITS)).await;
    run.on().await;
    hub.a_person_disarms().await;
    let why = failure(&run.ended().await);
    assert!(why.contains(LOST) && why.contains("a person stopped it"), "{why}");
    assert_eq!(millivolts(hub.output(0).await), SAFE, "{:?}", run.lines);
    hub.stop().await;
}

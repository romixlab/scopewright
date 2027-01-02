//! The gate of the stage, call by call. What a script does there is tested with the language (`sw_script_rhai`).

use crate::commands::Commands;
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Settings};
use sw_api_types::{SessionSpan, SessionTime};
use sw_demo_commands::gates::{Meter, Metered, Scene};
use sw_script::pace::Turn;
use sw_script::{Allowance, CommandKind, Pace, Share, unasked};
use sw_session_host::host::{Clock, Tasks};
use sw_session_host::lock::locked;
use sw_session_host::{SystemClock, Threads};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

fn commands() -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16])
}

#[test]
fn of_all_commands_of_the_app_only_the_listed_ones_pass_the_gate() {
    let commands = commands();
    let scene = Scene::open(&*commands.process).expect("the stage opens");
    let table = block_on(scene.api().table()).expect("the commands are known");
    let methods: Vec<&str> = table
        .iter()
        .filter(|command| command.kind == CommandKind::Method)
        .map(|command| command.path.as_str())
        .collect();
    assert!(methods.contains(&"session.open"), "{methods:?}");
    for path in methods.into_iter().filter(|path| !unasked::UNASKED.contains(path)) {
        let ids = table.find(path).expect("a command").ids;
        let answer = block_on(scene.bounded().request(&CallContext::local(), &ids, PathOp::Call(Vec::new())));
        let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(error.contains("is refused on a start page"), "`{path}`: {error}");
    }
}

#[test]
fn the_stage_has_no_device_and_one_session() {
    let commands = commands();
    let scene = Scene::open(&*commands.process).expect("the stage opens");
    let table = block_on(scene.api().table()).expect("the commands are known");
    assert!(table.iter().all(|command| !command.is_of_device));
    assert_eq!(scene.process.sessions().len(), 1);
    assert_ne!(
        scene.process.focused().id,
        commands.focused(),
        "what a window keeps of one session never meets the other"
    );
    assert_eq!(commands.process.sessions().len(), 1, "the person's own is as it was");
}

/// A clock a test moves on.
#[derive(Default)]
struct Moved(Mutex<i64>);

impl Clock for Moved {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(*locked(&self.0)))
    }

    fn wall_zero(&self) -> sw_capture::Tick {
        sw_capture::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(core::future::ready(()))
    }
}

#[test]
fn the_work_of_an_analysis_counts_towards_the_share_of_the_script() {
    let clock = Arc::new(Moved::default());
    let pace = Arc::new(Pace::new(Allowance {
        free: Nanos::new(0),
        share: Share::bounded(10),
        over: Nanos::new(1_000),
        above_max: Nanos::new(1_000_000),
        stretch_max: Nanos::new(1_000_000),
    }));
    let tasks = Metered {
        rest: Arc::new(Threads),
        meter: Meter { pace: pace.clone(), clock: clock.clone() },
    };
    assert_eq!(pace.turn(clock.now()), Turn::On);
    let (done, is_done) = futures_channel::oneshot::channel();
    let works = clock.clone();
    let work = Box::pin(async move {
        *locked(&works.0) += SessionSpan::new(5_000).get();
    });
    tasks.spawn("sw-analysis", work).expect("a thread");
    let last = Box::new(move || done.send(()).expect("the test waits for it"));
    // the pace takes the time in as the work ends
    while pace.turn(clock.now()) == Turn::On {
        std::thread::yield_now();
    }
    tasks.blocking("sw-last", last).expect("a thread");
    block_on(is_done).expect("blocking work runs too");
    assert!(matches!(pace.turn(clock.now()), Turn::Hold(_)));
}

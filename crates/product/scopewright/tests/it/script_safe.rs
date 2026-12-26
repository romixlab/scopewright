//! A script whose process hangs or is killed leaves its safe values (SCR-9): the app sets them, as `on_end` cannot run.
#![cfg(target_os = "linux")]

use futures_lite::future::block_on;
use std::process::Command;
use sw_api::Scopewright as _;
use sw_panel_testkit::Bench;
use sw_script_api::{ScriptRunOwned, ScriptRunStateOwned, Scripts as _};
use wire_weaver::CallContext;

use crate::keep::until;
use crate::scripts_run::{start, status, worker_beside};
use crate::settled::TestSession;
use crate::ui::app_on;

/// Leaves the supply on with a limit of its own.
const BEFORE: &str = r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.2 V") } };"##;
/// Switches it on with another limit, says so and waits.
const RUNS: &str = r##"safe(#{ "pw0.plug.vbus_mode": "ForceOff" });
on_end(|| print("on_end"));
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
print("on");
sleep(q("1 h"));"##;

/// The processes of scripts this test's program started.
fn workers() -> Vec<u32> {
    let own = std::process::id();
    let listed = std::fs::read_dir("/proc").expect("Linux lists its processes");
    let pids = listed.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
    let is_worker = |pid: &u32| {
        // one that ended meanwhile is none
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let after_name = stat.rsplit_once(") ").map_or("", |(_, rest)| rest);
        stat.contains("(sw_worker") && after_name.split(' ').nth(1) == Some(own.to_string().as_str())
    };
    pids.filter(is_worker).collect()
}

/// Whether every thread of process `pid` stands still: a signal is sent before it takes hold.
fn is_frozen(pid: u32) -> bool {
    let threads = std::fs::read_dir(format!("/proc/{pid}/task")).expect("the process is there");
    let stands = |stat: String| stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('T'));
    threads
        .filter_map(Result::ok)
        .all(|thread| std::fs::read_to_string(thread.path().join("stat")).is_ok_and(stands))
}

/// How a run ends whose process got `signal`, and is then stopped when `stops`; the mode of the supply after it, and
/// what was printed.
fn after(signal: &str, stops: bool) -> (ScriptRunOwned, String, Vec<String>) {
    worker_beside();
    let session = TestSession::new("roman", [1; 16]);
    let dongle = Bench::start();
    session.commands().mount("pw0", dongle.mock.api()).expect("pw0 is a role");
    let mut h = app_on(session.clone());
    let mode = || dongle.mock.look(|state| format!("{:?}", state.plug_vbus_mode));
    let output = |run| {
        let page = block_on(session.served().scripts().output(&CallContext::local(), run, ww_si::Index::new(0), 100));
        page.expect("kept").lines.iter().map(|line| line.text.to_string()).collect::<Vec<_>>()
    };

    let before = start(&session, "before", BEFORE);
    until(&mut h, "the end of the first script", |_| status(&session, before).ended.is_some());
    assert!(mode().contains("ForceOn"), "the supply was on before: {}", mode());
    until(&mut h, "its process is gone", |_| workers().is_empty());

    let run = start(&session, "runs", RUNS);
    until(&mut h, "the script waits", |_| output(run).iter().any(|line| line == "on"));
    let workers = workers();
    let [worker] = workers.as_slice() else {
        panic!("one process runs it: {workers:?}")
    };
    let sent = Command::new("kill").args([signal, &worker.to_string()]).status().expect("kill is there");
    assert!(sent.success());
    if stops {
        until(&mut h, "the process stands still", |_| is_frozen(*worker));
        block_on(session.served().scripts().stop(&CallContext::local(), run)).expect("the run is known");
    }
    until(&mut h, "the end of the script", |_| status(&session, run).ended.is_some());
    (status(&session, run), mode(), output(run))
}

#[test]
fn a_killed_script_leaves_the_safe_value() {
    let (run, mode, lines) = after("-KILL", false);
    assert!(matches!(run.state, ScriptRunStateOwned::Failed { .. }), "{run:?}");
    assert_eq!(mode, "ForceOff", "not the value from before: {lines:?}");
    assert!(run.left_on.is_empty(), "{:?}", run.left_on);
    assert!(!lines.iter().any(|line| line == "on_end"), "its on_end could not run");
}

#[test]
fn a_hung_script_leaves_the_safe_value() {
    let (run, mode, lines) = after("-STOP", true);
    assert!(
        matches!(&run.state, ScriptRunStateOwned::Failed { error } if error.message.contains("did not stop")),
        "{run:?}"
    );
    assert_eq!(mode, "ForceOff", "not the value from before: {lines:?}");
    assert!(run.left_on.is_empty(), "{:?}", run.left_on);
}

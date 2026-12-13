//! What a call leaves in the app's own log: its check by the gate, its wait, the device call, the write of its act.

use crate::Bench;
use logweaver_marks::fakes::{Collect, Owned};
use logweaver_marks::{Drain, Filter, Level};
use std::time::Duration;

/// The marks named `name`, each as its arguments in the order they were set.
fn marks<'a>(log: &'a Collect, name: &str) -> Vec<Vec<&'a Owned>> {
    let ids: Vec<_> = log.callsites.iter().filter(|(_, site)| site.name() == name).map(|(id, _)| *id).collect();
    let of_name = log.marks.iter().filter(|mark| ids.contains(&mark.callsite));
    of_name.map(|mark| mark.args.iter().map(|(_, value)| value).collect()).collect()
}

fn text(text: &str) -> Owned {
    Owned::Str(text.to_owned())
}

const CYCLE: &str = "devices.PW-1.plug.vbus_cycle";

#[tokio::test(start_paused = true)]
async fn an_approved_call_is_logged_from_the_gate_to_the_tape() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    bench.approve_next().await;
    call.await.expect("the task ends").expect("the cycle runs");
    let mut log = Collect::default();
    Drain::new().drain(&mut log);

    let checks = marks(&log, "gate.check");
    assert!(checks.contains(&vec![&text(CYCLE), &text("hold")]), "{checks:?}");
    assert!(checks.contains(&vec![&text("actors.answer"), &text("allow")]), "{checks:?}");
    let held = marks(&log, "call.held");
    assert_eq!(held, [[&text("approved"), &Owned::I64(2_000_000_000), &text(CYCLE)]]);
    let calls = marks(&log, "device.call");
    assert!(
        calls
            .iter()
            .any(|call| call.first() == Some(&&Owned::Bool(true)) && call.last() == Some(&&text(CYCLE))),
        "{calls:?}"
    );
    assert_eq!(marks(&log, "tape.record_act"), [[&text(CYCLE)]]);
    assert!(log.marks.iter().all(|mark| !mark.args_lost), "every argument fits its mark");
}

#[tokio::test(start_paused = true)]
async fn a_call_given_up_while_it_waits_is_logged() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    call.abort();
    call.await.expect_err("the call was given up");
    let mut log = Collect::default();
    Drain::new().drain(&mut log);
    assert_eq!(marks(&log, "call.held"), [[&text("given up"), &Owned::I64(0), &text(CYCLE)]]);
    assert!(marks(&log, "device.call").is_empty(), "nothing reached the device");
}
